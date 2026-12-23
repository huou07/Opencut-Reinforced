use crate::{
    ClipContent, ClipId, ClipSettings, HeldSequence, MAX_TIMELINE_MARKERS, ProjectTimeline,
    RationalRate, RationalTime, SequenceCanvas, ShutterInterval, TimeRange, TimelineScope,
    TimelineTrack, TrackId, TrackKind, TrackState,
};
use serde_json::Value;

use super::media::deserialize_canonical_media_id;
use super::*;

/// The commands a held sequence's timeline may be edited with.
///
/// Everything that edits a TIMELINE and nothing that edits the project around it: no
/// media, no shader or sequence registry, no project rename, and no undo or redo (a
/// history entry is about the document, and the inside of a sequence is not a document
/// of its own). The list is deliberately the timeline's own verbs rather than a new
/// set, so a verb added for the root is one line away from working inside a sequence
/// and its rules are never duplicated.
pub const SEQUENCE_EDIT_COMMANDS: [&str; 26] = [
    TIMELINE_TRACK_ADD_ID,
    TIMELINE_TRACK_REMOVE_ID,
    TIMELINE_TRACK_SET_STATE_ID,
    TIMELINE_TRACK_MOVE_ID,
    TIMELINE_CLIP_INSERT_ID,
    TIMELINE_CLIP_INSERT_CONTENT_ID,
    TIMELINE_CAPTIONS_IMPORT_ID,
    TIMELINE_CLIP_MOVE_ID,
    TIMELINE_CLIPS_MOVE_ID,
    TIMELINE_CLIP_UPDATE_ID,
    TIMELINE_CLIP_DELETE_ID,
    TIMELINE_CLIP_TRIM_ID,
    TIMELINE_CLIP_SPLIT_ID,
    TIMELINE_CLIP_DUCK_ID,
    TIMELINE_CLIP_SLIP_ID,
    TIMELINE_CLIP_ROLL_ID,
    TIMELINE_CLIP_SLIDE_ID,
    TIMELINE_CLIP_RIPPLE_DELETE_ID,
    TIMELINE_CLIPS_LINK_ID,
    TIMELINE_MARKER_ADD_ID,
    TIMELINE_MARKER_MOVE_ID,
    TIMELINE_MARKER_RENAME_ID,
    TIMELINE_MARKER_DELETE_ID,
    // `timeline.sequence.settings` is NOT here even though the list once carried it: it is a
    // QUERY (`QUERIES`, `TIMELINE_SEQUENCE_SETTINGS_ID`), so `apply_sequence_timeline_command`
    // looked it up in `COMMANDS` and answered `unknown command` — an entry in the allow-list
    // that could never run, promising a verb that did not exist. A lane that checks every id
    // against `command_catalog()` found it (2026-12-05). Reading a held sequence's own rate,
    // canvas and shutter is `project.sequence.timeline`, which is a read and needs no door.
    // A sequence's shutter is read by the renderer: `render_with_background` integrates the
    // window the nested programme states, so a shot authored at 180 degrees really is drawn
    // with motion blur. Leaving the verb out made that value settable only on the ROOT, which
    // is the empty half of a feature the renderer already honours.
    TIMELINE_SEQUENCE_SET_SHUTTER_ID,
    // And its frame rate and canvas are read by the SAME nested programme — they decide how
    // long a frame is and how big the picture is, so a sequence could otherwise only ever have
    // the rate and size it was created with. Every one of the three is a value the renderer
    // applies; a value it does NOT apply (a sequence's own master or buses) is refused instead.
    TIMELINE_SEQUENCE_SET_FRAME_RATE_ID,
    TIMELINE_SEQUENCE_SET_CANVAS_ID,
];

/// Whether any clip on `track` is a compound clip naming `sequence_id`.
///
/// One predicate for the two scans the removal performs, because a rule written twice is a
/// rule that will disagree with itself. It once lived only in the root scan.
fn draws_sequence(track: &crate::TimelineTrack, sequence_id: crate::SequenceId) -> bool {
    track
        .clips()
        .iter()
        .any(|clip| clip.content().sequence_id() == Some(sequence_id))
}

impl ProjectSession {
    pub(super) fn apply_timeline_track_add(
        &mut self,
        arguments: Value,
        schema_version: u64,
    ) -> Result<ChangeSet, OperationError> {
        let arguments: TimelineTrackAddArguments = serde_json::from_value(arguments)
            .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
        if schema_version == 1 && matches!(arguments.kind, TrackKind::Text | TrackKind::Caption) {
            return Err(OperationError::new(
                OperationErrorCode::UnsupportedCommandSchema,
            ));
        }
        let tracks = self.project.timeline().tracks();
        if tracks.iter().any(|track| track.id() == arguments.track_id) {
            return Err(OperationError::new(
                OperationErrorCode::TimelineTrackIdAlreadyExists,
            ));
        }
        if tracks.len() >= crate::MAX_TIMELINE_TRACKS {
            return Err(OperationError::new(
                OperationErrorCode::TimelineLimitExceeded,
            ));
        }

        let index = tracks.len();
        let after_revision = self
            .project_revision()
            .checked_next()
            .map_err(|_| OperationError::new(OperationErrorCode::RevisionOverflow))?;
        let (change_set, history_entry) =
            timeline_change_sets(ProjectChange::TimelineTrackAdded {
                track_id: arguments.track_id,
                track_kind: arguments.kind,
                track_state: TrackState::DEFAULT,
                index,
            })?;
        self.project
            .try_reserve_timeline_tracks(1)
            .map_err(|_| OperationError::new(OperationErrorCode::HistoryStorageFailure))?;
        self.history
            .undo
            .try_reserve(1)
            .map_err(|_| OperationError::new(OperationErrorCode::HistoryStorageFailure))?;

        let track = TimelineTrack::empty_for_command(arguments.track_id, arguments.kind);
        self.project
            .insert_timeline_track_for_command(index, track, after_revision);
        self.history.push_undo(history_entry);
        Ok(change_set)
    }

    pub(super) fn apply_timeline_track_remove(
        &mut self,
        arguments: Value,
    ) -> Result<ChangeSet, OperationError> {
        let arguments: TimelineTrackRemoveArguments = serde_json::from_value(arguments)
            .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
        let Some(index) = self
            .project
            .timeline()
            .tracks()
            .iter()
            .position(|track| track.id() == arguments.track_id)
        else {
            return Err(OperationError::new(
                OperationErrorCode::TimelineTrackNotFound,
            ));
        };
        let track = &self.project.timeline().tracks()[index];
        if !track.clips().is_empty() {
            return Err(OperationError::new(
                OperationErrorCode::TimelineTrackNotEmpty,
            ));
        }
        if track.state().locked() {
            return Err(OperationError::new(OperationErrorCode::TimelineTrackLocked));
        }
        let kind = track.kind();
        let state = track.state().clone();
        let after_revision = self
            .project_revision()
            .checked_next()
            .map_err(|_| OperationError::new(OperationErrorCode::RevisionOverflow))?;
        let (change_set, history_entry) =
            timeline_change_sets(ProjectChange::TimelineTrackRemoved {
                track_id: arguments.track_id,
                track_kind: kind,
                track_state: state,
                index,
            })?;
        self.history
            .undo
            .try_reserve(1)
            .map_err(|_| OperationError::new(OperationErrorCode::HistoryStorageFailure))?;

        self.project
            .remove_timeline_track_for_command(index, after_revision);
        self.history.push_undo(history_entry);
        Ok(change_set)
    }

    pub(super) fn apply_timeline_track_set_state(
        &mut self,
        arguments: Value,
    ) -> Result<ChangeSet, OperationError> {
        let arguments: TimelineTrackSetStateArguments = serde_json::from_value(arguments)
            .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
        let track_index = find_timeline_track_index(&self.project, arguments.track_id)
            .ok_or_else(|| OperationError::new(OperationErrorCode::TimelineTrackNotFound))?;
        if !arguments.state.is_valid() {
            return Err(OperationError::new(OperationErrorCode::InvalidArguments));
        }
        let before = self.project.timeline().tracks()[track_index]
            .state()
            .clone();
        if before == arguments.state {
            return Ok(ChangeSet::default());
        }
        let after_revision = self
            .project_revision()
            .checked_next()
            .map_err(|_| OperationError::new(OperationErrorCode::RevisionOverflow))?;
        let (change_set, history_entry) =
            timeline_change_sets(ProjectChange::TimelineTrackStateChanged {
                track_id: arguments.track_id,
                before,
                after: arguments.state.clone(),
            })?;
        self.history
            .undo
            .try_reserve(1)
            .map_err(|_| OperationError::new(OperationErrorCode::HistoryStorageFailure))?;

        self.project.set_timeline_track_state_for_command(
            track_index,
            arguments.state,
            after_revision,
        );
        self.history.push_undo(history_entry);
        Ok(change_set)
    }

    pub(super) fn apply_timeline_clip_insert(
        &mut self,
        arguments: Value,
    ) -> Result<ChangeSet, OperationError> {
        let arguments: TimelineClipInsertArguments = serde_json::from_value(arguments)
            .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
        let track_id = arguments.track_id;
        let track_index = find_timeline_track_index(&self.project, track_id)
            .ok_or_else(|| OperationError::new(OperationErrorCode::TimelineTrackNotFound))?;
        let track = &self.project.timeline().tracks()[track_index];
        if track.state().locked() {
            return Err(OperationError::new(OperationErrorCode::TimelineTrackLocked));
        }
        let mode = arguments.mode;
        let split_clip_id = arguments.overwrite_split_clip_id;
        let clip = arguments.into_clip_state(track.kind())?;
        if mode.is_insert() {
            self.insert_timeline_clip_state(track_id, track_index, clip)
        } else {
            self.overwrite_timeline_clip_state(track_id, track_index, clip, split_clip_id)
        }
    }

    pub(super) fn apply_timeline_clip_insert_content(
        &mut self,
        arguments: Value,
    ) -> Result<ChangeSet, OperationError> {
        let arguments: TimelineClipInsertContentArguments = serde_json::from_value(arguments)
            .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
        let track_id = arguments.track_id;
        let track_index = find_timeline_track_index(&self.project, track_id)
            .ok_or_else(|| OperationError::new(OperationErrorCode::TimelineTrackNotFound))?;
        if self.project.timeline().tracks()[track_index]
            .state()
            .locked()
        {
            return Err(OperationError::new(OperationErrorCode::TimelineTrackLocked));
        }
        let clip = arguments.into_clip_state()?;
        self.insert_timeline_clip_state(track_id, track_index, clip)
    }

    /// Inserts a clip and clears the range it occupies, in one transaction.
    ///
    /// A clip the new span fully covers is removed; a clip the span crosses at its
    /// head is shortened; a clip the span crosses at its tail is moved and its
    /// source advanced; a clip the span lands strictly inside is split into a head
    /// fragment (which keeps the original id) and a tail fragment that takes the
    /// caller's id. The whole range is one history entry, so undo restores exactly
    /// what the insert replaced.
    pub(super) fn overwrite_timeline_clip_state(
        &mut self,
        track_id: TrackId,
        track_index: usize,
        clip: TimelineClipState,
        split_clip_id: Option<ClipId>,
    ) -> Result<ChangeSet, OperationError> {
        if find_timeline_clip(&self.project, clip.clip_id).is_some() {
            return Err(OperationError::new(
                OperationErrorCode::TimelineClipIdAlreadyExists,
            ));
        }
        if split_clip_id
            .is_some_and(|id| id == clip.clip_id || find_timeline_clip(&self.project, id).is_some())
        {
            return Err(OperationError::new(
                OperationErrorCode::TimelineClipIdAlreadyExists,
            ));
        }
        let track_kind = self.project.timeline().tracks()[track_index].kind();
        // A containment split adds one clip on top of the insert itself.
        ensure_timeline_clip_capacity(
            &self.project,
            track_index,
            2,
            2,
            crate::MAX_TIMELINE_CLIPS,
            crate::MAX_TIMELINE_CLIPS_PER_TRACK,
        )?;
        let new_start = clip.timeline_start;
        let new_end = timeline_clip_end(&clip)?;
        let before = track_states(&self.project, track_index)?;
        let mut after: Vec<TimelineClipState> = Vec::new();
        after
            .try_reserve(before.len() + 2)
            .map_err(|_| OperationError::new(OperationErrorCode::HistoryStorageFailure))?;
        for existing in &before {
            let existing_end = timeline_clip_end(existing)?;
            if existing.timeline_start >= new_end || new_start >= existing_end {
                after.push(existing.clone());
                continue;
            }
            let covers_head = new_start <= existing.timeline_start;
            let covers_tail = new_end >= existing_end;
            if covers_head && covers_tail {
                continue;
            }
            if covers_tail {
                let duration = new_start
                    .checked_sub(existing.timeline_start)
                    .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
                if !duration.is_positive() {
                    return Err(OperationError::new(OperationErrorCode::TimelineOverlap));
                }
                // The new clip lands on this one's tail, so the head survives
                // with its own entrance and loses the exit the cut replaced.
                after.push(existing.recut(
                    RationalTime::ZERO,
                    duration,
                    trim_content_end(&existing.content, duration)?,
                    true,
                    false,
                ));
                continue;
            }
            if covers_head {
                let delta = new_end
                    .checked_sub(existing.timeline_start)
                    .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
                let duration = existing_end
                    .checked_sub(new_end)
                    .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
                if !duration.is_positive() {
                    return Err(OperationError::new(OperationErrorCode::TimelineOverlap));
                }
                // The new clip lands on this one's head, so the tail survives
                // with its own exit and loses the entrance the cut replaced; its
                // keyframes rebase onto the new start so they stay on the picture.
                after.push(TimelineClipState {
                    timeline_start: new_end,
                    ..existing.recut(
                        delta,
                        duration,
                        trim_content_start(&existing.content, delta, duration)?,
                        false,
                        true,
                    )
                });
                continue;
            }
            let Some(fragment_id) = split_clip_id else {
                return Err(OperationError::new(
                    OperationErrorCode::TimelineOverwriteSplitRequiresClipId,
                ));
            };
            let head_duration = new_start
                .checked_sub(existing.timeline_start)
                .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
            let tail_delta = new_end
                .checked_sub(existing.timeline_start)
                .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
            let tail_duration = existing_end
                .checked_sub(new_end)
                .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
            if !head_duration.is_positive() || !tail_duration.is_positive() {
                return Err(OperationError::new(OperationErrorCode::TimelineOverlap));
            }
            // The new clip lands inside this one and divides it in two: the
            // head fragment keeps the original entrance, the tail fragment keeps
            // the original exit, and the cut this introduces belongs to neither.
            after.push(existing.recut(
                RationalTime::ZERO,
                head_duration,
                trim_content_end(&existing.content, head_duration)?,
                true,
                false,
            ));
            after.push(TimelineClipState {
                clip_id: fragment_id,
                timeline_start: new_end,
                ..existing.recut(
                    tail_delta,
                    tail_duration,
                    trim_content_start(&existing.content, tail_delta, tail_duration)?,
                    false,
                    true,
                )
            });
        }
        let index = after
            .iter()
            .take_while(|state| state.timeline_start < new_start)
            .count();
        after.insert(index, clip);
        validate_track_states(&self.project, track_kind, &after)?;
        let clips = states_into_domain(after.clone())?;
        let after_revision = self
            .project_revision()
            .checked_next()
            .map_err(|_| OperationError::new(OperationErrorCode::RevisionOverflow))?;
        let (_, history_entry) = timeline_change_sets(ProjectChange::TimelineClipsOverwritten {
            track_id,
            before: before.clone(),
            after: after.clone(),
        })?;
        self.history
            .undo
            .try_reserve(1)
            .map_err(|_| OperationError::new(OperationErrorCode::HistoryStorageFailure))?;
        self.project
            .replace_timeline_track_clips_for_command(track_index, clips, after_revision);
        self.history.push_undo(history_entry);
        let (change_set, _) = timeline_change_sets(ProjectChange::TimelineClipsOverwritten {
            track_id,
            before,
            after,
        })?;
        Ok(change_set)
    }

    /// Trims a clip's end and moves every later clip on the track by the same
    /// delta, so shortening closes the gap and lengthening opens one.
    ///
    /// `delta = new_end - old_end` is negative when the clip shortens. Clips before
    /// the trimmed one never move, and `validate_track_states` proves the shifted
    /// list is still ordered and positive, so a shift that would cross a boundary is
    /// rejected rather than written.
    pub(super) fn ripple_trim_timeline_clip_end(
        &mut self,
        track_id: TrackId,
        track_index: usize,
        index: usize,
        before: TimelineClipState,
        after: TimelineClipState,
        old_end: RationalTime,
    ) -> Result<ChangeSet, OperationError> {
        let track_kind = self.project.timeline().tracks()[track_index].kind();
        let new_end = timeline_clip_end(&after)?;
        let delta = new_end
            .checked_sub(old_end)
            .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
        let mut states = track_states(&self.project, track_index)?;
        states[index] = after.clone();
        for state in states.iter_mut().skip(index + 1) {
            state.timeline_start = state
                .timeline_start
                .checked_add(delta)
                .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
        }
        validate_track_states(&self.project, track_kind, &states)?;
        let clips = states_into_domain(states.clone())?;
        let after_revision = self
            .project_revision()
            .checked_next()
            .map_err(|_| OperationError::new(OperationErrorCode::RevisionOverflow))?;
        let before_states = states_before_ripple(&states, index, &before)?;
        let (_, history_entry) = timeline_change_sets(ProjectChange::TimelineClipsRippleTrimmed {
            track_id,
            before: before_states.clone(),
            after: states.clone(),
        })?;
        self.history
            .undo
            .try_reserve(1)
            .map_err(|_| OperationError::new(OperationErrorCode::HistoryStorageFailure))?;
        self.project
            .replace_timeline_track_clips_for_command(track_index, clips, after_revision);
        self.history.push_undo(history_entry);
        let (change_set, _) = timeline_change_sets(ProjectChange::TimelineClipsRippleTrimmed {
            track_id,
            before: before_states,
            after: states,
        })?;
        Ok(change_set)
    }

    pub(super) fn insert_timeline_clip_state(
        &mut self,
        track_id: TrackId,
        track_index: usize,
        clip: TimelineClipState,
    ) -> Result<ChangeSet, OperationError> {
        if find_timeline_clip(&self.project, clip.clip_id).is_some() {
            return Err(OperationError::new(
                OperationErrorCode::TimelineClipIdAlreadyExists,
            ));
        }
        ensure_timeline_clip_capacity(
            &self.project,
            track_index,
            1,
            1,
            crate::MAX_TIMELINE_CLIPS,
            crate::MAX_TIMELINE_CLIPS_PER_TRACK,
        )?;
        let index = clip_insertion_index(&self.project, track_index, &clip, None)?;
        let after_revision = self
            .project_revision()
            .checked_next()
            .map_err(|_| OperationError::new(OperationErrorCode::RevisionOverflow))?;
        let (change_set, history_entry) =
            timeline_change_sets(ProjectChange::TimelineClipInserted {
                track_id,
                index,
                clip: clip.clone(),
            })?;
        self.project
            .try_reserve_timeline_track_clips(track_index, 1)
            .map_err(|_| OperationError::new(OperationErrorCode::HistoryStorageFailure))?;
        self.history
            .undo
            .try_reserve(1)
            .map_err(|_| OperationError::new(OperationErrorCode::HistoryStorageFailure))?;

        self.project.insert_timeline_clip_for_command(
            track_index,
            index,
            clip.into_domain(),
            after_revision,
        );
        self.history.push_undo(history_entry);
        Ok(change_set)
    }

    /// Moves a clip's source window without moving the clip.
    ///
    /// A slip changes which part of the media the clip shows while its timeline
    /// start and duration stay exactly where they were, so a cut never moves. The
    /// resulting content is validated by the same `validate_track_states` every
    /// other edit uses, which is what refuses a slip past the end of the media
    /// instead of letting the clip reference material that does not exist.
    /// Moves a track to another position in the track list.
    ///
    /// Order is presentation-visible but canonical: it decides which track a clip
    /// lands on when a client names one by index, and which track is "the first
    /// video track" everywhere. A move therefore goes through the command path and
    /// is undoable like any other edit. The track keeps its id, kind, state and
    /// clips; only its position changes.
    pub(super) fn apply_timeline_track_move(
        &mut self,
        arguments: Value,
    ) -> Result<ChangeSet, OperationError> {
        let arguments: TimelineTrackMoveArguments = serde_json::from_value(arguments)
            .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
        let from_index = find_timeline_track_index(&self.project, arguments.track_id)
            .ok_or_else(|| OperationError::new(OperationErrorCode::TimelineTrackNotFound))?;
        let track_count = self.project.timeline().tracks().len();
        if arguments.to_index >= track_count {
            return Err(OperationError::new(OperationErrorCode::InvalidArguments));
        }
        if from_index == arguments.to_index {
            return Ok(ChangeSet::default());
        }
        let after_revision = self
            .project_revision()
            .checked_next()
            .map_err(|_| OperationError::new(OperationErrorCode::RevisionOverflow))?;
        let (change_set, history_entry) =
            timeline_change_sets(ProjectChange::TimelineTrackMoved {
                track_id: arguments.track_id,
                from_index,
                to_index: arguments.to_index,
            })?;
        self.history
            .undo
            .try_reserve(1)
            .map_err(|_| OperationError::new(OperationErrorCode::HistoryStorageFailure))?;
        self.project.move_timeline_track_for_command(
            from_index,
            arguments.to_index,
            after_revision,
        );
        self.history.push_undo(history_entry);
        Ok(change_set)
    }

    pub(super) fn apply_timeline_clip_slip(
        &mut self,
        arguments: Value,
    ) -> Result<ChangeSet, OperationError> {
        let arguments: TimelineClipSlipArguments = serde_json::from_value(arguments)
            .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
        let Some((track_index, index)) = find_timeline_clip(&self.project, arguments.clip_id)
        else {
            return Err(OperationError::new(
                OperationErrorCode::TimelineClipNotFound,
            ));
        };
        let track = &self.project.timeline().tracks()[track_index];
        if track.state().locked() {
            return Err(OperationError::new(OperationErrorCode::TimelineTrackLocked));
        }
        let track_id = track.id();
        let before = TimelineClipState::from(&track.clips()[index]);
        let delta = arguments.delta.into_time()?;
        if !delta.is_positive() && !delta.is_negative() {
            return Ok(ChangeSet::default());
        }
        let after = TimelineClipState {
            content: slip_content(&before.content, delta)?,
            ..before.clone()
        };
        if before == after {
            return Ok(ChangeSet::default());
        }
        let mut states = track_states(&self.project, track_index)?;
        states[index] = after.clone();
        validate_track_states(&self.project, track.kind(), &states)?;
        let after_revision = self
            .project_revision()
            .checked_next()
            .map_err(|_| OperationError::new(OperationErrorCode::RevisionOverflow))?;
        let (change_set, history_entry) =
            timeline_change_sets(ProjectChange::TimelineClipUpdated {
                track_id,
                index,
                before,
                after: after.clone(),
            })?;
        self.history
            .undo
            .try_reserve(1)
            .map_err(|_| OperationError::new(OperationErrorCode::HistoryStorageFailure))?;
        self.project.replace_timeline_clip_for_command(
            track_index,
            index,
            after.into_domain(),
            after_revision,
        );
        self.history.push_undo(history_entry);
        Ok(change_set)
    }

    /// Moves the boundary between two adjacent clips without moving either clip as
    /// a whole: the left clip's end and the right clip's start move by the same
    /// delta, and the right clip's source advances with its start.
    ///
    /// The two clips must be exactly adjacent — a gap means there is no shared
    /// boundary to roll — and both must keep a positive duration with their source
    /// inside the media, which `validate_track_states` proves rather than trusting
    /// the arithmetic above it.
    pub(super) fn apply_timeline_clip_roll(
        &mut self,
        arguments: Value,
    ) -> Result<ChangeSet, OperationError> {
        let arguments: TimelineClipRollArguments = serde_json::from_value(arguments)
            .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
        let Some((track_index, index)) = find_timeline_clip(&self.project, arguments.clip_id)
        else {
            return Err(OperationError::new(
                OperationErrorCode::TimelineClipNotFound,
            ));
        };
        let track = &self.project.timeline().tracks()[track_index];
        if track.state().locked() {
            return Err(OperationError::new(OperationErrorCode::TimelineTrackLocked));
        }
        let track_id = track.id();
        let track_kind = track.kind();
        let before = track_states(&self.project, track_index)?;
        let Some(left) = before.get(index).cloned() else {
            return Err(OperationError::new(
                OperationErrorCode::TimelineClipNotFound,
            ));
        };
        let Some(right) = before.get(index + 1).cloned() else {
            return Err(OperationError::new(
                OperationErrorCode::TimelineClipNotFound,
            ));
        };
        let left_end = timeline_clip_end(&left)?;
        if right.timeline_start != left_end {
            return Err(OperationError::new(OperationErrorCode::InvalidArguments));
        }
        let delta = arguments.delta.into_time()?;
        if !delta.is_positive() && !delta.is_negative() {
            return Ok(ChangeSet::default());
        }
        let new_boundary = left_end
            .checked_add(delta)
            .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
        // Both sides must keep a positive duration; anything else is not a roll.
        let left_duration = new_boundary
            .checked_sub(left.timeline_start)
            .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
        let right_end = timeline_clip_end(&right)?;
        let right_duration = right_end
            .checked_sub(new_boundary)
            .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
        if !left_duration.is_positive() || !right_duration.is_positive() {
            return Err(OperationError::new(OperationErrorCode::InvalidArguments));
        }
        // A roll moves the shared boundary, so the left clip keeps its entrance
        // and loses its exit while the right clip keeps its exit and loses its
        // entrance. Both halve-and-shift rules land in `recut`, which is what
        // keeps a transition on the right edge of a rolled pair from being
        // copied onto the new boundary as well.
        let after_left = left.recut(
            RationalTime::ZERO,
            left_duration,
            trim_content_end(&left.content, left_duration)?,
            true,
            false,
        );
        let after_right = TimelineClipState {
            timeline_start: new_boundary,
            ..right.recut(
                delta,
                right_duration,
                trim_content_start(&right.content, delta, right_duration)?,
                false,
                true,
            )
        };
        let mut after = before.clone();
        after[index] = after_left;
        after[index + 1] = after_right;
        validate_track_states(&self.project, track_kind, &after)?;
        let clips = states_into_domain(after.clone())?;
        let after_revision = self
            .project_revision()
            .checked_next()
            .map_err(|_| OperationError::new(OperationErrorCode::RevisionOverflow))?;
        let (_, history_entry) = timeline_change_sets(ProjectChange::TimelineClipsRolled {
            track_id,
            before: before.clone(),
            after: after.clone(),
        })?;
        self.history
            .undo
            .try_reserve(1)
            .map_err(|_| OperationError::new(OperationErrorCode::HistoryStorageFailure))?;
        self.project
            .replace_timeline_track_clips_for_command(track_index, clips, after_revision);
        self.history.push_undo(history_entry);
        let (change_set, _) = timeline_change_sets(ProjectChange::TimelineClipsRolled {
            track_id,
            before,
            after,
        })?;
        Ok(change_set)
    }

    /// Moves a clip in time and lets its neighbours absorb the move.
    ///
    /// The clip keeps its duration and its source; the clip before it gives up or
    /// gains the same amount at its end, and the clip after it does the same at its
    /// start with its source advancing. A slide therefore never opens a gap or an
    /// overlap. It needs a clip on both sides that exactly touches this one, and
    /// both neighbours must keep a positive duration with their source inside the
    /// media, which `validate_track_states` proves.
    pub(super) fn apply_timeline_clip_slide(
        &mut self,
        arguments: Value,
    ) -> Result<ChangeSet, OperationError> {
        let arguments: TimelineClipSlideArguments = serde_json::from_value(arguments)
            .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
        let Some((track_index, index)) = find_timeline_clip(&self.project, arguments.clip_id)
        else {
            return Err(OperationError::new(
                OperationErrorCode::TimelineClipNotFound,
            ));
        };
        let track = &self.project.timeline().tracks()[track_index];
        if track.state().locked() {
            return Err(OperationError::new(OperationErrorCode::TimelineTrackLocked));
        }
        let track_id = track.id();
        let track_kind = track.kind();
        let before = track_states(&self.project, track_index)?;
        if index == 0 || index + 1 >= before.len() {
            // A slide is defined by the neighbours it borrows from; at either end
            // of the track there is nothing to slide against. Said in its own words
            // because `InvalidArguments` sent a caller to check the `--delta`.
            return Err(OperationError::new(
                OperationErrorCode::TimelineSlideNeedsBothNeighbours,
            ));
        }
        let previous = before[index - 1].clone();
        let moving = before[index].clone();
        let next = before[index + 1].clone();
        let old_start = moving.timeline_start;
        let old_end = timeline_clip_end(&moving)?;
        if timeline_clip_end(&previous)? != old_start || next.timeline_start != old_end {
            // The clip has neighbours, but one of them does not touch it: a slide
            // borrows span from an edge that is shared, and there is none to borrow.
            return Err(OperationError::new(
                OperationErrorCode::TimelineSlideNeighboursMustTouch,
            ));
        }
        let delta = arguments.delta.into_time()?;
        if !delta.is_positive() && !delta.is_negative() {
            return Ok(ChangeSet::default());
        }
        let new_start = old_start
            .checked_add(delta)
            .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
        let new_end = old_end
            .checked_add(delta)
            .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
        let previous_duration = new_start
            .checked_sub(previous.timeline_start)
            .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
        let next_end = timeline_clip_end(&next)?;
        let next_duration = next_end
            .checked_sub(new_end)
            .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
        if !previous_duration.is_positive() || !next_duration.is_positive() {
            // The clip and its neighbours all touch, so the request is well formed
            // and the AMOUNT is what cannot be done: a neighbour would be consumed.
            return Err(OperationError::new(
                OperationErrorCode::TimelineSlideWouldEmptyNeighbour,
            ));
        }
        let mut after = before.clone();
        after[index - 1] = previous.recut(
            RationalTime::ZERO,
            previous_duration,
            trim_content_end(&previous.content, previous_duration)?,
            true,
            false,
        );
        after[index] = TimelineClipState {
            timeline_start: new_start,
            ..moving
        };
        after[index + 1] = TimelineClipState {
            timeline_start: new_end,
            ..next.recut(
                delta,
                next_duration,
                trim_content_start(&next.content, delta, next_duration)?,
                false,
                true,
            )
        };
        validate_track_states(&self.project, track_kind, &after)?;
        let clips = states_into_domain(after.clone())?;
        let after_revision = self
            .project_revision()
            .checked_next()
            .map_err(|_| OperationError::new(OperationErrorCode::RevisionOverflow))?;
        let (_, history_entry) = timeline_change_sets(ProjectChange::TimelineClipsSlid {
            track_id,
            before: before.clone(),
            after: after.clone(),
        })?;
        self.history
            .undo
            .try_reserve(1)
            .map_err(|_| OperationError::new(OperationErrorCode::HistoryStorageFailure))?;
        self.project
            .replace_timeline_track_clips_for_command(track_index, clips, after_revision);
        self.history.push_undo(history_entry);
        let (change_set, _) = timeline_change_sets(ProjectChange::TimelineClipsSlid {
            track_id,
            before,
            after,
        })?;
        Ok(change_set)
    }

    pub(super) fn apply_timeline_clip_update(
        &mut self,
        arguments: Value,
    ) -> Result<ChangeSet, OperationError> {
        let arguments: TimelineClipUpdateArguments = serde_json::from_value(arguments)
            .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
        let Some((track_index, index)) = find_timeline_clip(&self.project, arguments.clip_id)
        else {
            return Err(OperationError::new(
                OperationErrorCode::TimelineClipNotFound,
            ));
        };
        let track = &self.project.timeline().tracks()[track_index];
        if track.state().locked() {
            return Err(OperationError::new(OperationErrorCode::TimelineTrackLocked));
        }
        let track_id = track.id();
        let before = TimelineClipState::from(&track.clips()[index]);
        let timeline_duration = arguments.timeline_duration.into_time()?;
        // `timeline.clip.update` is how every timing-only edit reaches the model:
        // a speed change, a shorter title, the CLI's `set-text --duration` and the
        // inspector's duration field all resend the clip's own settings alongside
        // the new duration. A settings payload identical to what the clip already
        // had therefore means "the caller is changing the timing, not the look",
        // and the look must be reflowed onto the new length instead of validated
        // against it: otherwise a keyframe, transition or fade that no longer fits
        // turns a legal edit into `INVALID_ARGUMENTS` with no usable explanation.
        // A payload that differs is a deliberate settings edit and keeps the strict
        // bounds of R2/R4/R5.
        let settings = if arguments.settings == before.settings {
            before
                .settings
                .clone()
                .recut(RationalTime::ZERO, timeline_duration, true, true)
        } else {
            arguments.settings
        };
        let after = TimelineClipState {
            clip_id: before.clip_id,
            timeline_start: before.timeline_start,
            timeline_duration,
            content: arguments.content,
            settings,
            link: before.link,
        };
        if before == after {
            return Ok(ChangeSet::default());
        }
        let mut states = track_states(&self.project, track_index)?;
        states[index] = after.clone();
        validate_track_states(&self.project, track.kind(), &states)?;
        let after_revision = self
            .project_revision()
            .checked_next()
            .map_err(|_| OperationError::new(OperationErrorCode::RevisionOverflow))?;
        let (change_set, history_entry) =
            timeline_change_sets(ProjectChange::TimelineClipUpdated {
                track_id,
                index,
                before,
                after: after.clone(),
            })?;
        self.history
            .undo
            .try_reserve(1)
            .map_err(|_| OperationError::new(OperationErrorCode::HistoryStorageFailure))?;

        self.project.replace_timeline_clip_for_command(
            track_index,
            index,
            after.into_domain(),
            after_revision,
        );
        self.history.push_undo(history_entry);
        Ok(change_set)
    }

    /// Resizes a clip's timeline duration by moving one edge, keeping the
    /// other edge fixed and every other clip on the track still.
    ///
    /// Unlike the trim verb, a video or audio clip keeps its source span: the
    /// playback rate is recomputed as `old_rate * old_duration / new_duration`
    /// so the whole source range fills the new duration instead of being cut.
    /// A still image has no temporal source to preserve, so only its displayed
    /// duration changes and its rate stays put. One command, one undo entry.
    pub(super) fn apply_timeline_clip_resize(
        &mut self,
        arguments: Value,
    ) -> Result<ChangeSet, OperationError> {
        let arguments: TimelineClipResizeArguments = serde_json::from_value(arguments)
            .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
        let target = arguments.timeline_time.into_time()?;
        let Some((track_index, index)) = find_timeline_clip(&self.project, arguments.clip_id)
        else {
            return Err(OperationError::new(
                OperationErrorCode::TimelineClipNotFound,
            ));
        };
        let track = &self.project.timeline().tracks()[track_index];
        if track.state().locked() {
            return Err(OperationError::new(OperationErrorCode::TimelineTrackLocked));
        }
        let track_id = track.id();
        let track_kind = track.kind();
        let before = TimelineClipState::from(&track.clips()[index]);
        if !matches!(before.content, ClipContent::Media { .. }) {
            return Err(OperationError::new(
                OperationErrorCode::TimelineClipKindIncompatible,
            ));
        }
        let before_end = timeline_clip_end(&before)?;
        let current_edge = match arguments.edge {
            TimelineTrimEdge::Start => before.timeline_start,
            TimelineTrimEdge::End => before_end,
        };
        if target == current_edge {
            return Ok(ChangeSet::default());
        }
        let (timeline_start, timeline_duration) = match arguments.edge {
            TimelineTrimEdge::Start => {
                if target.is_negative() {
                    return Err(OperationError::new(
                        OperationErrorCode::TimelineClipStartInvalid,
                    ));
                }
                if target >= before_end {
                    return Err(OperationError::new(
                        OperationErrorCode::TimelineClipDurationInvalid,
                    ));
                }
                let duration = before_end
                    .checked_sub(target)
                    .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
                (target, duration)
            }
            TimelineTrimEdge::End => {
                if target <= before.timeline_start {
                    return Err(OperationError::new(
                        OperationErrorCode::TimelineClipDurationInvalid,
                    ));
                }
                let duration = target
                    .checked_sub(before.timeline_start)
                    .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
                (before.timeline_start, duration)
            }
        };
        let content = match before.content.clone() {
            ClipContent::Media {
                media_id,
                source_range,
                playback_rate,
                reversed,
                frozen,
            } => {
                let media = self
                    .project
                    .media_items()
                    .iter()
                    .find(|item| item.id() == media_id)
                    .ok_or_else(|| OperationError::new(OperationErrorCode::MediaNotFound))?;
                let (source_range, playback_rate) =
                    if crate::media_probe::is_still_image_format(media.metadata().format_names()) {
                        let duration = playback_rate.apply(timeline_duration).map_err(|_| {
                            OperationError::new(OperationErrorCode::InvalidArguments)
                        })?;
                        (
                            TimeRange::new(source_range.start(), duration).map_err(|_| {
                                OperationError::new(OperationErrorCode::InvalidArguments)
                            })?,
                            playback_rate,
                        )
                    } else {
                        let rate =
                            RationalRate::ratio_between(source_range.duration(), timeline_duration)
                                .map_err(|_| {
                                    OperationError::new(OperationErrorCode::InvalidArguments)
                                })?;
                        (source_range, rate)
                    };
                ClipContent::Media {
                    media_id,
                    source_range,
                    playback_rate,
                    reversed,
                    frozen,
                }
            }
            _ => unreachable!("media content checked above"),
        };
        let settings =
            before
                .settings
                .clone()
                .recut(RationalTime::ZERO, timeline_duration, true, true);
        let after = TimelineClipState {
            clip_id: before.clip_id,
            timeline_start,
            timeline_duration,
            content,
            settings,
            link: before.link,
        };
        if before == after {
            return Ok(ChangeSet::default());
        }
        let mut states = track_states(&self.project, track_index)?;
        states[index] = after.clone();
        validate_track_states(&self.project, track_kind, &states)?;
        let after_revision = self
            .project_revision()
            .checked_next()
            .map_err(|_| OperationError::new(OperationErrorCode::RevisionOverflow))?;
        let (change_set, history_entry) =
            timeline_change_sets(ProjectChange::TimelineClipUpdated {
                track_id,
                index,
                before,
                after: after.clone(),
            })?;
        self.history
            .undo
            .try_reserve(1)
            .map_err(|_| OperationError::new(OperationErrorCode::HistoryStorageFailure))?;
        self.project.replace_timeline_clip_for_command(
            track_index,
            index,
            after.into_domain(),
            after_revision,
        );
        self.history.push_undo(history_entry);
        Ok(change_set)
    }

    pub(super) fn apply_timeline_clip_delete(
        &mut self,
        arguments: Value,
    ) -> Result<ChangeSet, OperationError> {
        let arguments: TimelineClipDeleteArguments = serde_json::from_value(arguments)
            .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
        let Some((track_index, index)) = find_timeline_clip(&self.project, arguments.clip_id)
        else {
            return Err(OperationError::new(
                OperationErrorCode::TimelineClipNotFound,
            ));
        };
        if self.project.timeline().tracks()[track_index]
            .state()
            .locked()
        {
            return Err(OperationError::new(OperationErrorCode::TimelineTrackLocked));
        }
        // A member of a link group takes its group with it. The group's other
        // members are unlinked in the SAME change, because a group left with one
        // clip is a group of one — a document the file refuses to read, so
        // deleting one half of a pair would fail as a storage error with nothing
        // written and nothing said about why.
        let deleting = self.project.timeline().tracks()[track_index].clips()[index].clone();
        if let Some(link) = deleting.link() {
            return self.apply_grouped_clip_delete(link, track_index, index, false);
        }
        let track_id = self.project.timeline().tracks()[track_index].id();
        let clip =
            TimelineClipState::from(&self.project.timeline().tracks()[track_index].clips()[index]);
        let after_revision = self
            .project_revision()
            .checked_next()
            .map_err(|_| OperationError::new(OperationErrorCode::RevisionOverflow))?;
        let (change_set, history_entry) =
            timeline_change_sets(ProjectChange::TimelineClipDeleted {
                track_id,
                index,
                clip,
            })?;
        self.history
            .undo
            .try_reserve(1)
            .map_err(|_| OperationError::new(OperationErrorCode::HistoryStorageFailure))?;

        self.project
            .remove_timeline_clip_for_command(track_index, index, after_revision);
        self.history.push_undo(history_entry);
        Ok(change_set)
    }

    pub(super) fn apply_timeline_clip_trim(
        &mut self,
        arguments: Value,
    ) -> Result<ChangeSet, OperationError> {
        let arguments: TimelineClipTrimArguments = serde_json::from_value(arguments)
            .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
        let target = arguments.timeline_time.into_time()?;
        let Some((track_index, index)) = find_timeline_clip(&self.project, arguments.clip_id)
        else {
            return Err(OperationError::new(
                OperationErrorCode::TimelineClipNotFound,
            ));
        };

        let track = &self.project.timeline().tracks()[track_index];
        let track_id = track.id();
        let before = TimelineClipState::from(&track.clips()[index]);
        if track.state().locked() {
            return Err(OperationError::new(OperationErrorCode::TimelineTrackLocked));
        }
        let timeline_end = timeline_clip_end(&before)?;
        let current_edge = match arguments.edge {
            TimelineTrimEdge::Start => before.timeline_start,
            TimelineTrimEdge::End => timeline_end,
        };
        if target == current_edge {
            return Ok(ChangeSet::default());
        }

        let after = match arguments.edge {
            TimelineTrimEdge::Start => {
                if target.is_negative() || target >= timeline_end {
                    return Err(OperationError::new(OperationErrorCode::InvalidArguments));
                }
                let delta = target
                    .checked_sub(before.timeline_start)
                    .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
                let duration = timeline_end
                    .checked_sub(target)
                    .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
                // Trimming only moves this clip's own edge, so it keeps the
                // transitions and fades on both of its edges (shortened when the
                // clip no longer has room for them), and its keyframes move onto
                // the new start so the animation stays attached to the picture
                // the trim left behind. Refusing the edit instead left an
                // animated clip impossible to trim shorter than its last keyframe.
                TimelineClipState {
                    timeline_start: target,
                    ..before.recut(
                        delta,
                        duration,
                        trim_content_start(&before.content, delta, duration)?,
                        true,
                        true,
                    )
                }
            }
            TimelineTrimEdge::End => {
                if target <= before.timeline_start {
                    return Err(OperationError::new(OperationErrorCode::InvalidArguments));
                }
                let duration = target
                    .checked_sub(before.timeline_start)
                    .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
                before.reflowed(duration, trim_content_end(&before.content, duration)?)
            }
        };

        if let Some(link) = before.link {
            return self.apply_linked_clip_trim(
                link,
                track_index,
                index,
                &after,
                arguments.edge,
                arguments.ripple,
            );
        }

        if arguments.ripple {
            if arguments.edge != TimelineTrimEdge::End {
                return Err(OperationError::new(OperationErrorCode::InvalidArguments));
            }
            return self.ripple_trim_timeline_clip_end(
                track_id,
                track_index,
                index,
                before,
                after,
                timeline_end,
            );
        }

        let mut states = track_states(&self.project, track_index)?;
        states[index] = after.clone();
        validate_track_states(&self.project, track.kind(), &states)?;
        let after_revision = self
            .project_revision()
            .checked_next()
            .map_err(|_| OperationError::new(OperationErrorCode::RevisionOverflow))?;
        let (change_set, history_entry) =
            timeline_change_sets(ProjectChange::TimelineClipTrimmed {
                track_id,
                index,
                before,
                after: after.clone(),
            })?;
        self.history
            .undo
            .try_reserve(1)
            .map_err(|_| OperationError::new(OperationErrorCode::HistoryStorageFailure))?;

        self.project.replace_timeline_clip_for_command(
            track_index,
            index,
            after.into_domain(),
            after_revision,
        );
        self.history.push_undo(history_entry);
        Ok(change_set)
    }

    /// Lowers one audio clip wherever another track's voice clips overlap it.
    ///
    /// The project model has static clip gain, so the edit is expressed as a
    /// whole-track replacement: the music clip is split at every overlapping
    /// voice boundary and the overlapping segments get the duck gain. The voice
    /// track may be a video track, whose clips carry their own soundtrack, so a
    /// talking-head take can duck the music too. Reusing
    /// `TimelineClipsOverwritten` keeps this one history entry and one undo step,
    /// unlike a client issuing split and update commands one by one.
    pub(super) fn apply_timeline_clip_duck(
        &mut self,
        arguments: Value,
    ) -> Result<ChangeSet, OperationError> {
        let arguments: TimelineClipDuckArguments = serde_json::from_value(arguments)
            .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
        if !(-96_000..=-1_000).contains(&arguments.duck_millidecibels) {
            return Err(OperationError::new(OperationErrorCode::InvalidArguments));
        }
        let Some((track_index, index)) = find_timeline_clip(&self.project, arguments.clip_id)
        else {
            return Err(OperationError::new(
                OperationErrorCode::TimelineClipNotFound,
            ));
        };
        let track = &self.project.timeline().tracks()[track_index];
        let track_id = track.id();
        if track_id != arguments.track_id {
            return Err(OperationError::new(
                OperationErrorCode::TimelineClipNotFound,
            ));
        }
        if track.state().locked() {
            return Err(OperationError::new(OperationErrorCode::TimelineTrackLocked));
        }
        if track.kind() != TrackKind::Audio {
            return Err(OperationError::new(
                OperationErrorCode::TimelineMediaIncompatible,
            ));
        }
        let Some(voice_index) = find_timeline_track_index(&self.project, arguments.voice_track_id)
        else {
            return Err(OperationError::new(
                OperationErrorCode::TimelineTrackNotFound,
            ));
        };
        // The voice can be a video clip's own soundtrack, not only a placed
        // audio clip, so the voice track may be either kind. The music track
        // stays audio: ducking rewrites its gain.
        if !matches!(
            self.project.timeline().tracks()[voice_index].kind(),
            TrackKind::Audio | TrackKind::Video
        ) {
            return Err(OperationError::new(
                OperationErrorCode::TimelineMediaIncompatible,
            ));
        }
        let before = track_states(&self.project, track_index)?;
        let music = before
            .get(index)
            .cloned()
            .ok_or_else(|| OperationError::new(OperationErrorCode::TimelineClipNotFound))?;
        let music_end = timeline_clip_end(&music)?;
        let voice_states = track_states(&self.project, voice_index)?;
        let mut intervals: Vec<(RationalTime, RationalTime)> = Vec::new();
        for voice in &voice_states {
            let voice_end = timeline_clip_end(voice)?;
            let start = voice.timeline_start.max(music.timeline_start);
            let end = voice_end.min(music_end);
            if start < end {
                intervals.push((start, end));
            }
        }
        if intervals.is_empty() {
            return Err(OperationError::new(
                OperationErrorCode::TimelineNothingToDuck,
            ));
        }
        intervals.sort_by_key(|interval| interval.0);
        let mut merged: Vec<(RationalTime, RationalTime)> = Vec::new();
        for (start, end) in intervals {
            if let Some(last) = merged.last_mut()
                && start <= last.1
            {
                last.1 = last.1.max(end);
                continue;
            }
            merged.push((start, end));
        }
        let mut boundaries: Vec<RationalTime> = Vec::new();
        for (start, end) in &merged {
            if *start > music.timeline_start && *start < music_end {
                boundaries.push(*start);
            }
            if *end > music.timeline_start && *end < music_end {
                boundaries.push(*end);
            }
        }
        boundaries.sort();
        boundaries.dedup();
        let mut segments: Vec<TimelineClipState> = Vec::new();
        let mut current = music.clone();
        for boundary in boundaries {
            let left_duration = boundary
                .checked_sub(current.timeline_start)
                .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
            let right_duration = current
                .timeline_duration
                .checked_sub(left_duration)
                .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
            let (left_content, right_content) =
                split_content(&current.content, left_duration, right_duration)?;
            // Ducking cuts the music at every voice boundary, so only the first
            // piece owns the clip's real entrance and only the last owns its real
            // exit; a boundary this command invents belongs to neither. Without
            // this, every segment replayed the music clip's fade in, fade out and
            // keyframes from its own top.
            let left_head = current
                .timeline_start
                .checked_sub(music.timeline_start)
                .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
            let right_head = boundary
                .checked_sub(music.timeline_start)
                .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
            segments.push(current.recut(
                left_head,
                left_duration,
                left_content,
                left_head.is_zero(),
                false,
            ));
            current = TimelineClipState {
                clip_id: ClipId::generate(),
                timeline_start: boundary,
                ..current.recut(right_head, right_duration, right_content, false, true)
            };
        }
        segments.push(current);
        for segment in &mut segments {
            let segment_end = timeline_clip_end(segment)?;
            let overlaps = merged
                .iter()
                .any(|(start, end)| segment.timeline_start < *end && segment_end > *start);
            if overlaps && let ClipSettings::Audio(audio) = &mut segment.settings {
                audio.gain_millidecibels = arguments.duck_millidecibels;
            }
        }
        let mut after = Vec::with_capacity(before.len().saturating_sub(1) + segments.len());
        after.extend_from_slice(&before[..index]);
        after.extend(segments);
        after.extend_from_slice(&before[index + 1..]);
        validate_track_states(&self.project, TrackKind::Audio, &after)?;
        let clips = states_into_domain(after.clone())?;
        let after_revision = self
            .project_revision()
            .checked_next()
            .map_err(|_| OperationError::new(OperationErrorCode::RevisionOverflow))?;
        let (_, history_entry) = timeline_change_sets(ProjectChange::TimelineClipsOverwritten {
            track_id,
            before: before.clone(),
            after: after.clone(),
        })?;
        self.history
            .undo
            .try_reserve(1)
            .map_err(|_| OperationError::new(OperationErrorCode::HistoryStorageFailure))?;
        self.project
            .replace_timeline_track_clips_for_command(track_index, clips, after_revision);
        self.history.push_undo(history_entry);
        let (change_set, _) = timeline_change_sets(ProjectChange::TimelineClipsOverwritten {
            track_id,
            before,
            after,
        })?;
        Ok(change_set)
    }

    pub(super) fn apply_timeline_clip_split(
        &mut self,
        arguments: Value,
    ) -> Result<ChangeSet, OperationError> {
        let arguments: TimelineClipSplitArguments = serde_json::from_value(arguments)
            .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
        let split_time = arguments.timeline_time.into_time()?;
        let Some((track_index, index)) = find_timeline_clip(&self.project, arguments.clip_id)
        else {
            return Err(OperationError::new(
                OperationErrorCode::TimelineClipNotFound,
            ));
        };
        if find_timeline_clip(&self.project, arguments.new_clip_id).is_some() {
            return Err(OperationError::new(
                OperationErrorCode::TimelineClipIdAlreadyExists,
            ));
        }
        ensure_timeline_clip_capacity(
            &self.project,
            track_index,
            1,
            1,
            crate::MAX_TIMELINE_CLIPS,
            crate::MAX_TIMELINE_CLIPS_PER_TRACK,
        )?;

        let track = &self.project.timeline().tracks()[track_index];
        if track.state().locked() {
            return Err(OperationError::new(OperationErrorCode::TimelineTrackLocked));
        }
        let track_id = track.id();
        let before = TimelineClipState::from(&track.clips()[index]);
        let original_end = timeline_clip_end(&before)?;
        if split_time <= before.timeline_start || split_time >= original_end {
            // The two edges are EQUAL and both wrong: a cut at the clip's own start leaves the
            // left half empty, a cut at its end leaves the right half empty. Naming the clip's
            // span is the only answer a person can act on — "operation arguments are invalid"
            // told them a number was wrong without saying which numbers were available.
            return Err(OperationError::new(
                OperationErrorCode::TimelineSplitPointOutsideClip,
            ));
        }
        let left_duration = split_time
            .checked_sub(before.timeline_start)
            .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
        let right_duration = before
            .timeline_duration
            .checked_sub(left_duration)
            .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
        let (left_content, right_content) =
            split_content(&before.content, left_duration, right_duration)?;
        // A split keeps the original clip's two outer edges where they were and
        // invents one new edge in the middle. Each half therefore keeps the
        // transition and audio fade on the edge it still owns and drops the one
        // that now belongs to its sibling, and each half's keyframes are rebased
        // onto its own span so the two halves replay the animation once between
        // them instead of twice from the top.
        let left_after = before.recut(RationalTime::ZERO, left_duration, left_content, true, false);
        let right_after = TimelineClipState {
            clip_id: arguments.new_clip_id,
            timeline_start: split_time,
            ..before.recut(left_duration, right_duration, right_content, false, true)
        };
        let mut states = track_states(&self.project, track_index)?;
        states[index] = left_after.clone();
        states
            .try_reserve(1)
            .map_err(|_| OperationError::new(OperationErrorCode::HistoryStorageFailure))?;
        states.insert(index + 1, right_after.clone());
        validate_track_states(&self.project, track.kind(), &states)?;
        let clips = states_into_domain(states)?;
        let after_revision = self
            .project_revision()
            .checked_next()
            .map_err(|_| OperationError::new(OperationErrorCode::RevisionOverflow))?;
        let (change_set, history_entry) = timeline_change_sets(ProjectChange::TimelineClipSplit {
            track_id,
            index,
            before,
            left_after,
            right_after,
        })?;
        self.project
            .try_reserve_timeline_track_clips(track_index, 1)
            .map_err(|_| OperationError::new(OperationErrorCode::HistoryStorageFailure))?;
        self.history
            .undo
            .try_reserve(1)
            .map_err(|_| OperationError::new(OperationErrorCode::HistoryStorageFailure))?;

        self.project
            .replace_timeline_track_clips_for_command(track_index, clips, after_revision);
        self.history.push_undo(history_entry);
        Ok(change_set)
    }

    pub(super) fn apply_timeline_clip_ripple_delete(
        &mut self,
        arguments: Value,
    ) -> Result<ChangeSet, OperationError> {
        let arguments: TimelineClipDeleteArguments = serde_json::from_value(arguments)
            .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
        let Some((track_index, index)) = find_timeline_clip(&self.project, arguments.clip_id)
        else {
            return Err(OperationError::new(
                OperationErrorCode::TimelineClipNotFound,
            ));
        };
        let track = &self.project.timeline().tracks()[track_index];
        if track.state().locked() {
            return Err(OperationError::new(OperationErrorCode::TimelineTrackLocked));
        }
        // A ripple delete of a group member closes the gap AND unlinks the
        // survivor, for the same reason the plain delete does: a group of one is
        // a document the file refuses to read.
        if let Some(link) = track.clips()[index].link() {
            return self.apply_grouped_clip_delete(link, track_index, index, true);
        }
        let track_id = track.id();
        let deleted_clip = TimelineClipState::from(&track.clips()[index]);
        let shift_duration = deleted_clip.timeline_duration;
        let shifted_count = track.clips().len().saturating_sub(index + 1);
        let mut states = track_states(&self.project, track_index)?;
        let before_fingerprint = timeline_states_fingerprint(&states);
        states.remove(index);
        for state in states.iter_mut().skip(index) {
            state.timeline_start = state
                .timeline_start
                .checked_sub(shift_duration)
                .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
        }
        validate_track_states(&self.project, track.kind(), &states)?;
        let after_fingerprint = timeline_states_fingerprint(&states);
        let clips = states_into_domain(states)?;
        let after_revision = self
            .project_revision()
            .checked_next()
            .map_err(|_| OperationError::new(OperationErrorCode::RevisionOverflow))?;
        let (change_set, mut history_entry) =
            timeline_change_sets(ProjectChange::TimelineClipRippleDeleted {
                track_id,
                index,
                deleted_clip,
                shifted_count,
                shift_duration,
            })?;
        history_entry.ripple_history_guard = Some(RippleHistoryGuard {
            before_fingerprint,
            after_fingerprint,
        });
        self.history
            .undo
            .try_reserve(1)
            .map_err(|_| OperationError::new(OperationErrorCode::HistoryStorageFailure))?;

        self.project
            .replace_timeline_track_clips_for_command(track_index, clips, after_revision);
        self.history.push_undo(history_entry);
        Ok(change_set)
    }

    /// Moves several clips on one track by the same delta as a single step.
    ///
    /// A group drag is one gesture and one undo: the change carries the whole
    /// track before and after, exactly like overwrite, because five separate
    /// moves would take five undos and could stop half-applied.
    pub(super) fn apply_timeline_clips_move(
        &mut self,
        arguments: Value,
    ) -> Result<ChangeSet, OperationError> {
        let arguments: TimelineClipsMoveArguments = serde_json::from_value(arguments)
            .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
        if arguments.clip_ids.is_empty() {
            return Err(OperationError::new(OperationErrorCode::InvalidArguments));
        }
        let track_id = arguments.track_id;
        let track_index = find_timeline_track_index(&self.project, track_id)
            .ok_or_else(|| OperationError::new(OperationErrorCode::TimelineTrackNotFound))?;
        let tracks = self.project.timeline().tracks();
        let track = &tracks[track_index];
        if track.state().locked() {
            return Err(OperationError::new(OperationErrorCode::TimelineTrackLocked));
        }
        let track_kind = track.kind();
        let before: Vec<TimelineClipState> =
            track.clips().iter().map(TimelineClipState::from).collect();
        let delta = arguments
            .delta
            .into_time()
            .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
        let mut after = before.clone();
        for clip_id in &arguments.clip_ids {
            let index = after
                .iter()
                .position(|state| state.clip_id == *clip_id)
                .ok_or_else(|| OperationError::new(OperationErrorCode::TimelineClipNotFound))?;
            let timeline_start = after[index]
                .timeline_start
                .checked_add(delta)
                .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
            after[index].timeline_start = timeline_start;
        }
        if after == before {
            return Ok(ChangeSet::default());
        }
        validate_track_states(&self.project, track_kind, &after)?;
        let clips = states_into_domain(after.clone())?;
        let after_revision = self
            .project_revision()
            .checked_next()
            .map_err(|_| OperationError::new(OperationErrorCode::RevisionOverflow))?;
        let (change_set, history_entry) =
            timeline_change_sets(ProjectChange::TimelineClipsOverwritten {
                track_id,
                before: before.clone(),
                after: after.clone(),
            })?;
        self.history
            .undo
            .try_reserve(1)
            .map_err(|_| OperationError::new(OperationErrorCode::HistoryStorageFailure))?;
        self.project
            .replace_timeline_track_clips_for_command(track_index, clips, after_revision);
        self.history.push_undo(history_entry);
        Ok(change_set)
    }

    pub(super) fn apply_timeline_clip_move(
        &mut self,
        arguments: Value,
    ) -> Result<ChangeSet, OperationError> {
        let arguments: TimelineClipMoveArguments = serde_json::from_value(arguments)
            .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
        let Some((from_track_index, from_index)) =
            find_timeline_clip(&self.project, arguments.clip_id)
        else {
            return Err(OperationError::new(
                OperationErrorCode::TimelineClipNotFound,
            ));
        };
        let to_track_index = find_timeline_track_index(&self.project, arguments.track_id)
            .ok_or_else(|| OperationError::new(OperationErrorCode::TimelineTrackNotFound))?;
        let tracks = self.project.timeline().tracks();
        let from_track = &tracks[from_track_index];
        let to_track = &tracks[to_track_index];
        if from_track.state().locked() || to_track.state().locked() {
            return Err(OperationError::new(OperationErrorCode::TimelineTrackLocked));
        }
        if from_track.kind() != to_track.kind() {
            return Err(OperationError::new(OperationErrorCode::InvalidArguments));
        }
        let current = TimelineClipState::from(&from_track.clips()[from_index]);
        let moved = TimelineClipState {
            timeline_start: arguments.timeline_start.into_time()?,
            ..current.clone()
        };
        validate_clip_state(&self.project, to_track.kind(), &moved)?;

        if from_track_index == to_track_index && moved.timeline_start == current.timeline_start {
            return Ok(ChangeSet::default());
        }

        // A linked clip takes its group with it, and it does so in ONE change so
        // that one undo puts the picture and its sound back together. This runs
        // before the single-clip path because a move that only carried the clip
        // that was dragged is exactly the edit a link exists to prevent.
        if let Some(link) = current.link {
            return self.apply_linked_clip_move(
                link,
                from_track_index,
                from_index,
                &current,
                &moved,
            );
        }

        if from_track_index != to_track_index {
            ensure_timeline_clip_capacity(
                &self.project,
                to_track_index,
                0,
                1,
                crate::MAX_TIMELINE_CLIPS,
                crate::MAX_TIMELINE_CLIPS_PER_TRACK,
            )?;
        }
        let to_index = clip_insertion_index(
            &self.project,
            to_track_index,
            &moved,
            Some(arguments.clip_id),
        )?;
        let after_revision = self
            .project_revision()
            .checked_next()
            .map_err(|_| OperationError::new(OperationErrorCode::RevisionOverflow))?;
        let (change_set, history_entry) = timeline_change_sets(ProjectChange::TimelineClipMoved {
            from_track_id: from_track.id(),
            from_index,
            to_track_id: to_track.id(),
            to_index,
            before: current.clone(),
            after: moved.clone(),
        })?;
        if from_track_index != to_track_index {
            self.project
                .try_reserve_timeline_track_clips(to_track_index, 1)
                .map_err(|_| OperationError::new(OperationErrorCode::HistoryStorageFailure))?;
        }
        self.history
            .undo
            .try_reserve(1)
            .map_err(|_| OperationError::new(OperationErrorCode::HistoryStorageFailure))?;

        self.project.move_timeline_clip_for_command(
            from_track_index,
            from_index,
            to_track_index,
            to_index,
            moved.timeline_start,
            after_revision,
        );
        self.history.push_undo(history_entry);
        Ok(change_set)
    }

    /// Puts the named clips in one link group, or takes them out of any.
    ///
    /// Links are recorded on the CLIPS rather than in a table, so linking is a
    /// write to each named clip and unlinking is a write of `None`. The group id
    /// is minted here when one is not supplied, and a caller that names an id is
    /// joining an existing group — which is how two clips become a pair without
    /// a second command.
    ///
    /// A group may hold more than one clip from the same track: two adjacent
    /// takes moved together is a real edit, and a link that refused it would be
    /// refusing the case a person reaches for when they have cut a scene in two.
    pub(super) fn apply_timeline_clips_link(
        &mut self,
        arguments: Value,
    ) -> Result<ChangeSet, OperationError> {
        let arguments: TimelineClipsLinkArguments = serde_json::from_value(arguments)
            .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
        if arguments.clip_ids.is_empty() {
            return Err(OperationError::new(OperationErrorCode::InvalidArguments));
        }
        // Unlinking clears the WHOLE group the named clips belong to, not only
        // the clips that were named. A link is carried by every member, so
        // clearing one of a pair would leave the other naming a group of one —
        // which validation refuses, and which would make half a group silently
        // keep a promise nothing else keeps.
        let links: Vec<crate::LinkId> = if arguments.unlink {
            let mut found: Vec<crate::LinkId> = Vec::new();
            for track in self.project.timeline().tracks() {
                for clip in track.clips() {
                    if let Some(link) = clip.link()
                        && arguments.link.is_some_and(|named| named == link)
                    {
                        found.push(link);
                    }
                    if let (Some(link), true) =
                        (clip.link(), arguments.clip_ids.contains(&clip.id()))
                        && !found.contains(&link)
                    {
                        found.push(link);
                    }
                }
            }
            found
        } else {
            Vec::new()
        };
        let link = if arguments.unlink {
            None
        } else {
            Some(arguments.link.unwrap_or_else(crate::LinkId::generate))
        };
        // The groups the named clips are leaving. A clip holds one id, so
        // linking a clip that is already in a group MOVES it, and the members it
        // left behind would each name a group of one - the state validation
        // refuses when the file is read. So a link reaches the old group as well
        // as the new one, and clears it there: the alternative is a command that
        // writes a project nobody can open again.
        let mut vacated: Vec<crate::LinkId> = Vec::new();
        if !arguments.unlink {
            for track in self.project.timeline().tracks() {
                for clip in track.clips() {
                    if !arguments.clip_ids.contains(&clip.id()) {
                        continue;
                    }
                    if let Some(held) = clip.link()
                        && Some(held) != link
                        && !vacated.contains(&held)
                    {
                        vacated.push(held);
                    }
                }
            }
        }
        let joins = |state: &TimelineClipState| -> bool {
            if !arguments.unlink {
                return arguments.clip_ids.contains(&state.clip_id)
                    || state.link.is_some_and(|held| vacated.contains(&held));
            }
            state.link.is_some_and(|held| links.contains(&held))
        };
        let tracks = self.project.timeline().tracks();
        let mut changes = Vec::new();
        let mut domains = Vec::new();
        let mut found = 0usize;
        let mut members = 0usize;
        for track in tracks {
            if !track
                .clips()
                .iter()
                .any(|clip| joins(&TimelineClipState::from(clip)))
            {
                continue;
            }
            if track.state().locked() {
                return Err(OperationError::new(OperationErrorCode::TimelineTrackLocked));
            }
            found += track
                .clips()
                .iter()
                .filter(|clip| arguments.clip_ids.contains(&clip.id()))
                .count();
            if arguments.unlink {
                members += track
                    .clips()
                    .iter()
                    .filter(|clip| clip.link().is_some_and(|held| links.contains(&held)))
                    .count();
            }
            let before: Vec<TimelineClipState> =
                track.clips().iter().map(TimelineClipState::from).collect();
            let mut after = before.clone();
            for state in &mut after {
                if !joins(state) {
                    continue;
                }
                state.link = if !arguments.unlink && !arguments.clip_ids.contains(&state.clip_id) {
                    None
                } else {
                    link
                };
            }
            if after == before {
                continue;
            }
            validate_track_states(&self.project, track.kind(), &after)?;
            domains.push(states_into_domain(after.clone())?);
            changes.push(crate::application::types::TimelineTrackClipsChange {
                track_id: track.id(),
                before,
                after,
            });
        }
        // Every named clip must have been found. A link that silently omitted
        // one would leave two clips believing they are a pair while the third
        // moves alone, which is worse than refusing.
        if found != arguments.clip_ids.len() {
            return Err(OperationError::new(
                OperationErrorCode::TimelineClipNotFound,
            ));
        }
        // A link needs at least TWO clips, and this check is where that is decided rather than
        // at the encoder. `ProjectTimeline::validate` refuses a group of one ("a link on its
        // own ... is the state a hand-edited file or a half-finished delete leaves behind"),
        // so a command that linked ONE clip mutated the project into a state its own writer
        // would not accept — and the failure surfaced on the NEXT command that saved, far from
        // the edit that caused it. Found by running `timeline link --clip <one id>`.
        //
        // Counted over the WHOLE timeline, not over the named clips: joining an existing group
        // with one more clip is legal even when only that clip is named, because the group it
        // joins already has its second member.
        if let Some(link) = link {
            let members = self
                .project
                .timeline()
                .tracks()
                .iter()
                .flat_map(|track| track.clips())
                .filter(|clip| {
                    // What the clip will carry once this command has run: the new link for
                    // the clips it joins, and nothing for the clips it vacates.
                    if joins(&TimelineClipState::from(*clip)) {
                        arguments.clip_ids.contains(&clip.id())
                    } else {
                        clip.link() == Some(link)
                    }
                })
                .count();
            if members < 2 {
                return Err(OperationError::new(
                    OperationErrorCode::TimelineLinkNeedsAnotherClip,
                ));
            }
        }
        // Unlinking a clip nobody linked is a no-op, not an error: the caller
        // asked for a state the project is already in.
        if arguments.unlink && members == 0 {
            return Ok(ChangeSet::default());
        }
        if changes.is_empty() {
            return Ok(ChangeSet::default());
        }
        let mut indices = Vec::new();
        indices
            .try_reserve(changes.len())
            .map_err(|_| OperationError::new(OperationErrorCode::HistoryStorageFailure))?;
        for change in &changes {
            indices.push(
                find_timeline_track_index(&self.project, change.track_id).ok_or_else(|| {
                    OperationError::new(OperationErrorCode::TimelineTrackNotFound)
                })?,
            );
        }
        let after_revision = self
            .project_revision()
            .checked_next()
            .map_err(|_| OperationError::new(OperationErrorCode::RevisionOverflow))?;
        let (change_set, history_entry) =
            timeline_change_sets(ProjectChange::TimelineClipsLinkChanged { tracks: changes })?;
        self.history
            .undo
            .try_reserve(1)
            .map_err(|_| OperationError::new(OperationErrorCode::HistoryStorageFailure))?;
        for (track_index, clips) in indices.into_iter().zip(domains) {
            self.project.replace_timeline_track_clips_for_command(
                track_index,
                clips,
                after_revision,
            );
        }
        self.history.push_undo(history_entry);
        Ok(change_set)
    }

    /// Deletes one member of a link group and unlinks whoever is left.
    ///
    /// The survivor must lose its group in the same change. A group of one is
    /// refused when the file is read, so leaving it would make the delete write a
    /// document the encoder rejects — the failure the real verb found was
    /// `STORAGE_FAILURE: project document is invalid`, which names neither the
    /// link nor the clip.
    fn apply_grouped_clip_delete(
        &mut self,
        link: crate::LinkId,
        track_index: usize,
        index: usize,
        ripple: bool,
    ) -> Result<ChangeSet, OperationError> {
        let tracks = self.project.timeline().tracks();
        let mut changes = Vec::new();
        let mut domains = Vec::new();
        let mut indices = Vec::new();
        for (member_index, track) in tracks.iter().enumerate() {
            let holds_member = track.clips().iter().any(|clip| clip.link() == Some(link));
            if !holds_member {
                continue;
            }
            // Every member's track has to be writable, because the change edits
            // all of them: an unlink on a locked track would be a silent edit of
            // a track the person froze.
            if track.state().locked() {
                return Err(OperationError::new(OperationErrorCode::TimelineTrackLocked));
            }
            let before: Vec<TimelineClipState> =
                track.clips().iter().map(TimelineClipState::from).collect();
            let removed_duration = if member_index == track_index && ripple {
                Some(before[index].timeline_duration)
            } else {
                None
            };
            let mut after = Vec::new();
            after
                .try_reserve(before.len())
                .map_err(|_| OperationError::new(OperationErrorCode::HistoryStorageFailure))?;
            for (clip_index, state) in before.iter().enumerate() {
                if member_index == track_index && clip_index == index {
                    continue;
                }
                let mut kept = state.clone();
                if kept.link == Some(link) {
                    kept.link = None;
                }
                // Closing the gap only ever moves later clips on the SAME track
                // backwards. The other members of the group keep their start:
                // the link exists so that a picture and its sound stay together,
                // and a ripple that pulled the sound early would be a desync the
                // person never asked for.
                if let Some(duration) = removed_duration
                    && clip_index > index
                {
                    kept.timeline_start = kept
                        .timeline_start
                        .checked_sub(duration)
                        .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
                }
                after.push(kept);
            }
            validate_track_states(&self.project, track.kind(), &after)?;
            domains.push(states_into_domain(after.clone())?);
            indices.push(member_index);
            changes.push(crate::application::types::TimelineTrackClipsChange {
                track_id: track.id(),
                before,
                after,
            });
        }
        // The clip that was named must have been in the group, or the group id
        // is stale and the caller is working from a project that has moved on.
        let removed = changes
            .iter()
            .any(|change| change.after.len() < change.before.len());
        if !removed {
            return Err(OperationError::new(
                OperationErrorCode::TimelineClipNotFound,
            ));
        }
        let after_revision = self
            .project_revision()
            .checked_next()
            .map_err(|_| OperationError::new(OperationErrorCode::RevisionOverflow))?;
        let change = if ripple {
            ProjectChange::TimelineClipRippleDeletedFromGroup { tracks: changes }
        } else {
            ProjectChange::TimelineClipDeletedFromGroup { tracks: changes }
        };
        let (change_set, history_entry) = timeline_change_sets(change)?;
        self.history
            .undo
            .try_reserve(1)
            .map_err(|_| OperationError::new(OperationErrorCode::HistoryStorageFailure))?;
        for (member_index, clips) in indices.into_iter().zip(domains) {
            self.project.replace_timeline_track_clips_for_command(
                member_index,
                clips,
                after_revision,
            );
        }
        self.history.push_undo(history_entry);
        Ok(change_set)
    }

    /// Trims every clip that carries `link` to the SAME edge time.
    ///
    /// A link says the clips belong to one take, so a trim that shortened only the
    /// picture would leave the sound running past it — the desync the link exists
    /// to prevent, arriving through the one gesture that never went through the
    /// link. The rule is absolute rather than a delta: the edge lands at the time
    /// the caller asked for, because two members starting a frame apart would
    /// otherwise keep that frame forever.
    ///
    /// A member that cannot reach that time is refused as a whole (its source may
    /// be too short to extend, or the result may collide with a neighbour), which
    /// is the same all-or-nothing rule the linked move follows.
    ///
    /// A ripple trim is refused while the clip is linked: closing the gap means
    /// shifting every later clip on EVERY member's track, and the members' tracks
    /// hold different neighbours, so the gesture would move clips nobody selected.
    fn apply_linked_clip_trim(
        &mut self,
        link: crate::LinkId,
        from_track_index: usize,
        from_index: usize,
        moved: &TimelineClipState,
        edge: TimelineTrimEdge,
        ripple: bool,
    ) -> Result<ChangeSet, OperationError> {
        if ripple {
            return Err(OperationError::new(
                OperationErrorCode::TimelineLinkedRippleUnsupported,
            ));
        }
        let edge_time = match edge {
            TimelineTrimEdge::Start => moved.timeline_start,
            TimelineTrimEdge::End => timeline_clip_end(moved)?,
        };
        let mut changes = Vec::new();
        let mut domains = Vec::new();
        for (track_index, track) in self.project.timeline().tracks().iter().enumerate() {
            if !track.clips().iter().any(|clip| clip.link() == Some(link)) {
                continue;
            }
            // The same refusal the move makes: a group whose member sits on a
            // locked track cannot be edited, because carrying the unlocked
            // members would separate them from the locked one.
            if track.state().locked() {
                return Err(OperationError::new(OperationErrorCode::TimelineTrackLocked));
            }
            let before: Vec<TimelineClipState> =
                track.clips().iter().map(TimelineClipState::from).collect();
            let mut after = before.clone();
            for (index, state) in after.iter_mut().enumerate() {
                if state.link != Some(link) {
                    continue;
                }
                if track_index == from_track_index && index == from_index {
                    *state = moved.clone();
                    continue;
                }
                *state = trimmed_to_edge(state, edge, edge_time)?;
            }
            validate_track_states(&self.project, track.kind(), &after)?;
            domains.push(states_into_domain(after.clone())?);
            changes.push(crate::application::types::TimelineTrackClipsChange {
                track_id: track.id(),
                before,
                after,
            });
        }
        if changes.is_empty() {
            return Ok(ChangeSet::default());
        }
        let mut indices = Vec::new();
        indices
            .try_reserve(changes.len())
            .map_err(|_| OperationError::new(OperationErrorCode::HistoryStorageFailure))?;
        for change in &changes {
            indices.push(
                find_timeline_track_index(&self.project, change.track_id).ok_or_else(|| {
                    OperationError::new(OperationErrorCode::TimelineTrackNotFound)
                })?,
            );
        }
        let after_revision = self
            .project_revision()
            .checked_next()
            .map_err(|_| OperationError::new(OperationErrorCode::RevisionOverflow))?;
        let (change_set, history_entry) =
            timeline_change_sets(ProjectChange::TimelineClipsLinkedTrimmed { tracks: changes })?;
        self.history
            .undo
            .try_reserve(1)
            .map_err(|_| OperationError::new(OperationErrorCode::HistoryStorageFailure))?;
        for (track_index, clips) in indices.into_iter().zip(domains) {
            self.project.replace_timeline_track_clips_for_command(
                track_index,
                clips,
                after_revision,
            );
        }
        self.history.push_undo(history_entry);
        Ok(change_set)
    }

    /// Moves every clip that carries `link` by the same delta as the one dragged.
    ///
    /// The delta comes from the dragged clip, not from a target per member: a
    /// group is a set of clips claiming they are in sync, so a move that put one
    /// of them somewhere its own delta does not explain would break the claim it
    /// was created to assert. Each member's track must be unlocked and every
    /// track's new list must validate, so a group that no longer fits is refused
    /// as a whole rather than landing halfway.
    fn apply_linked_clip_move(
        &mut self,
        link: crate::LinkId,
        from_track_index: usize,
        from_index: usize,
        current: &TimelineClipState,
        moved: &TimelineClipState,
    ) -> Result<ChangeSet, OperationError> {
        let delta = moved
            .timeline_start
            .checked_sub(current.timeline_start)
            .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
        let tracks = self.project.timeline().tracks();
        let mut changes = Vec::new();
        let mut domains = Vec::new();
        for (track_index, track) in tracks.iter().enumerate() {
            if !track.clips().iter().any(|clip| clip.link() == Some(link)) {
                continue;
            }
            // A group that reaches a locked track cannot move at all: carrying
            // the unlocked members and leaving the rest would separate them.
            if track.state().locked() {
                return Err(OperationError::new(OperationErrorCode::TimelineTrackLocked));
            }
            let before: Vec<TimelineClipState> =
                track.clips().iter().map(TimelineClipState::from).collect();
            let mut after = before.clone();
            for (index, state) in after.iter_mut().enumerate() {
                if state.link != Some(link) {
                    continue;
                }
                // The dragged clip lands exactly where the caller asked, so a
                // rounding difference between its own target and the group's
                // delta cannot leave it a frame off from its group.
                state.timeline_start = if track_index == from_track_index && index == from_index {
                    moved.timeline_start
                } else {
                    state
                        .timeline_start
                        .checked_add(delta)
                        .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?
                };
            }
            validate_track_states(&self.project, track.kind(), &after)?;
            domains.push(states_into_domain(after.clone())?);
            changes.push(crate::application::types::TimelineTrackClipsChange {
                track_id: track.id(),
                before,
                after,
            });
        }
        if changes.is_empty() {
            return Ok(ChangeSet::default());
        }
        let mut indices = Vec::new();
        indices
            .try_reserve(changes.len())
            .map_err(|_| OperationError::new(OperationErrorCode::HistoryStorageFailure))?;
        for change in &changes {
            indices.push(
                find_timeline_track_index(&self.project, change.track_id).ok_or_else(|| {
                    OperationError::new(OperationErrorCode::TimelineTrackNotFound)
                })?,
            );
        }
        let after_revision = self
            .project_revision()
            .checked_next()
            .map_err(|_| OperationError::new(OperationErrorCode::RevisionOverflow))?;
        let (change_set, history_entry) =
            timeline_change_sets(ProjectChange::TimelineClipsLinkedMoved { tracks: changes })?;
        self.history
            .undo
            .try_reserve(1)
            .map_err(|_| OperationError::new(OperationErrorCode::HistoryStorageFailure))?;
        for (track_index, clips) in indices.into_iter().zip(domains) {
            self.project.replace_timeline_track_clips_for_command(
                track_index,
                clips,
                after_revision,
            );
        }
        self.history.push_undo(history_entry);
        Ok(change_set)
    }

    pub(super) fn apply_timeline_sequence_set_frame_rate(
        &mut self,
        arguments: Value,
    ) -> Result<ChangeSet, OperationError> {
        let arguments: TimelineSequenceSetFrameRateArguments = serde_json::from_value(arguments)
            .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
        let before = self.project.timeline().sequence_frame_rate();
        let after = arguments
            .sequence_frame_rate
            .ok_or_else(|| OperationError::new(OperationErrorCode::InvalidArguments))?;
        if before == after {
            return Ok(ChangeSet::default());
        }
        let after_revision = self
            .project_revision()
            .checked_next()
            .map_err(|_| OperationError::new(OperationErrorCode::RevisionOverflow))?;
        let change_set = ChangeSet::timeline_sequence_frame_rate_changed(before, after)?;
        let history_entry = change_set.clone();
        self.history
            .undo
            .try_reserve(1)
            .map_err(|_| OperationError::new(OperationErrorCode::HistoryStorageFailure))?;

        self.project
            .set_sequence_frame_rate_for_command(after, after_revision);
        self.history.push_undo(history_entry);
        Ok(change_set)
    }

    /// Sets how long each output frame's shutter stays open.
    ///
    /// The width is validated here rather than at every read, so a project cannot
    /// hold a shutter the export would refuse: `ShutterInterval::new` bounds it,
    /// and a value past the bound is an invalid argument rather than a clamped
    /// one, because silently narrowing a shutter somebody asked for would make the
    /// picture disagree with the setting that produced it.
    pub(super) fn apply_timeline_sequence_set_shutter(
        &mut self,
        arguments: Value,
    ) -> Result<ChangeSet, OperationError> {
        let arguments: TimelineSequenceSetShutterArguments = serde_json::from_value(arguments)
            .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
        let before = self.project.timeline().shutter();
        let after = ShutterInterval::new(arguments.fraction_basis_points)
            .ok_or_else(|| OperationError::new(OperationErrorCode::InvalidArguments))?;
        if before == after {
            return Ok(ChangeSet::default());
        }
        let after_revision = self
            .project_revision()
            .checked_next()
            .map_err(|_| OperationError::new(OperationErrorCode::RevisionOverflow))?;
        let change_set = ChangeSet::timeline_shutter_changed(before, after)?;
        let history_entry = change_set.clone();
        self.history
            .undo
            .try_reserve(1)
            .map_err(|_| OperationError::new(OperationErrorCode::HistoryStorageFailure))?;
        self.project.set_shutter_for_command(after, after_revision);
        self.history.push_undo(history_entry);
        Ok(change_set)
    }

    pub(super) fn apply_timeline_sequence_set_canvas(
        &mut self,
        arguments: Value,
    ) -> Result<ChangeSet, OperationError> {
        let arguments: TimelineSequenceSetCanvasArguments = serde_json::from_value(arguments)
            .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
        let before = self.project.timeline().sequence_canvas();
        let after = arguments
            .sequence_canvas
            .ok_or_else(|| OperationError::new(OperationErrorCode::InvalidArguments))?;
        if before == after {
            return Ok(ChangeSet::default());
        }
        let after_revision = self
            .project_revision()
            .checked_next()
            .map_err(|_| OperationError::new(OperationErrorCode::RevisionOverflow))?;
        let change_set = ChangeSet::timeline_sequence_canvas_changed(before, after)?;
        let history_entry = change_set.clone();
        self.history
            .undo
            .try_reserve(1)
            .map_err(|_| OperationError::new(OperationErrorCode::HistoryStorageFailure))?;

        self.project
            .set_sequence_canvas_for_command(after, after_revision);
        self.history.push_undo(history_entry);
        Ok(change_set)
    }

    pub(super) fn apply_timeline_master_set(
        &mut self,
        arguments: Value,
    ) -> Result<ChangeSet, OperationError> {
        let arguments: TimelineMasterSetArguments = serde_json::from_value(arguments)
            .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
        let before = self.project.timeline().master().clone();
        let after = arguments.master;
        if !after.is_valid() {
            return Err(OperationError::new(OperationErrorCode::InvalidArguments));
        }
        if before == after {
            return Ok(ChangeSet::default());
        }
        let after_revision = self
            .project_revision()
            .checked_next()
            .map_err(|_| OperationError::new(OperationErrorCode::RevisionOverflow))?;
        let change_set = ChangeSet::timeline_master_changed(before, after.clone())?;
        let history_entry = change_set.clone();
        self.history
            .undo
            .try_reserve(1)
            .map_err(|_| OperationError::new(OperationErrorCode::HistoryStorageFailure))?;

        self.project.set_master_for_command(after, after_revision);
        self.history.push_undo(history_entry);
        Ok(change_set)
    }

    /// Replaces the project's named audio channels.
    ///
    /// The whole set at once, because a bus and the tracks feeding it are one
    /// mixer decision: an undo that restored a bus but not the tracks pointing at
    /// it would leave a file naming a channel that is not there. The tracks are
    /// checked here rather than left to validation, so the refusal names the
    /// problem instead of "invalid arguments".
    pub(super) fn apply_timeline_sequences_create(
        &mut self,
        arguments: Value,
    ) -> Result<ChangeSet, OperationError> {
        let arguments: TimelineSequencesCreateArguments = serde_json::from_value(arguments)
            .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
        // Three answers, not one. A person who typed a blank name, one who is out of
        // room, and a caller that reused an id are three different problems, and the
        // sentence the window shows is chosen from the code — so one code for all three
        // said "operation arguments are invalid" to each of them, which names nothing.
        let name = arguments.name.trim().to_owned();
        if name.is_empty() || name.len() > crate::MAX_SEQUENCE_NAME_BYTES {
            return Err(OperationError::new(
                OperationErrorCode::TimelineSequenceNameInvalid,
            ));
        }
        if self.project.sequence(arguments.sequence_id).is_some() {
            return Err(OperationError::new(
                OperationErrorCode::TimelineSequenceIdAlreadyExists,
            ));
        }
        if self.project.sequences().len() >= crate::MAX_HELD_SEQUENCES {
            return Err(OperationError::new(
                OperationErrorCode::TimelineSequenceLimitExceeded,
            ));
        }
        let frame_rate = arguments.frame_rate;
        // Zero, not `<= 0`: both parts are `u32`, so "not positive" is one value on
        // each side and the sign test this used to spell can never fire. A `RationalRate`
        // whose denominator is zero is not a rate — no frame can be placed against it —
        // and a numerator of zero is a still timeline nobody asked for.
        if frame_rate.numerator() == 0 || frame_rate.denominator() == 0 {
            return Err(OperationError::new(OperationErrorCode::InvalidArguments));
        }
        let mut timeline = ProjectTimeline::default();
        timeline.set_sequence_frame_rate_for_command(Some(frame_rate));
        timeline.set_sequence_canvas_for_command(Some(arguments.canvas));
        let sequence = HeldSequence::new(arguments.sequence_id, name, timeline);
        self.apply_sequence_registry_change(move |sequences| sequences.push(sequence))
    }

    /// Gives a held sequence a different name.
    ///
    /// A name is the one thing about a sequence that has nothing to do with what it draws,
    /// and it is what a person picks a shot by — so a project that could only ever hold the
    /// name typed at creation is a picker full of "Shot A" copies the moment a first guess was
    /// wrong. The rule is the SAME one creation applies (`TimelineSequenceNameInvalid`), read
    /// from the same place, so a name that could be created can be renamed to and one that
    /// could not is refused with the sentence that says why.
    ///
    /// Two sequences may share a name on purpose: a name is not an identifier here, and the
    /// picker disambiguates by what a sequence HOLDS. An id may not be reused, which creation
    /// already enforces.
    pub(super) fn apply_timeline_sequences_rename(
        &mut self,
        arguments: Value,
    ) -> Result<ChangeSet, OperationError> {
        let arguments: TimelineSequencesRenameArguments = serde_json::from_value(arguments)
            .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
        let name = arguments.name.trim().to_owned();
        if name.is_empty() || name.len() > crate::MAX_SEQUENCE_NAME_BYTES {
            return Err(OperationError::new(
                OperationErrorCode::TimelineSequenceNameInvalid,
            ));
        }
        if self.project.sequence(arguments.sequence_id).is_none() {
            return Err(OperationError::new(
                OperationErrorCode::TimelineSequenceNotFound,
            ));
        }
        self.apply_sequence_registry_change(move |sequences| {
            if let Some(index) = sequences
                .iter()
                .position(|held| held.id() == arguments.sequence_id)
            {
                sequences[index] = sequences[index].with_name(name);
            }
        })
    }

    pub(super) fn apply_timeline_sequences_remove(
        &mut self,
        arguments: Value,
    ) -> Result<ChangeSet, OperationError> {
        let arguments: TimelineSequencesRemoveArguments = serde_json::from_value(arguments)
            .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
        // Refused while a compound clip still names it. A removal that left a
        // dangling reference would not be an edit, it would be a project that can no
        // longer be saved: the encoder refuses the state the command would create.
        //
        // Every sequence is scanned, not only the root. A compound clip sitting on a held
        // sequence's own track names its target just as plainly, and the root-only scan let
        // `timeline.sequences.remove` delete a sequence that a sequence still drew — the
        // command reported success and produced a project the encoder then refused, so the
        // next save failed with no edit in between to explain it. The sequence being removed
        // is skipped: its own clips are going with it.
        let named = self
            .project
            .timeline()
            .tracks()
            .iter()
            .any(|track| draws_sequence(track, arguments.sequence_id))
            || self
                .project
                .sequences()
                .iter()
                .filter(|sequence| sequence.id() != arguments.sequence_id)
                .any(|sequence| {
                    sequence
                        .timeline()
                        .tracks()
                        .iter()
                        .any(|track| draws_sequence(track, arguments.sequence_id))
                });
        if named {
            return Err(OperationError::new(
                OperationErrorCode::TimelineSequenceInUse,
            ));
        }
        let id = arguments.sequence_id;
        self.apply_sequence_registry_change(move |sequences| {
            sequences.retain(|sequence| sequence.id() != id)
        })
    }

    /// Runs one registry mutation through the revision, history and change-set path.
    ///
    /// Shared by create and remove so a third verb cannot forget one of the four
    /// things a mutation must do: change the project, bump the revision, record an
    /// undo entry, and report the net change.
    fn apply_sequence_registry_change(
        &mut self,
        mutate: impl FnOnce(&mut Vec<HeldSequence>),
    ) -> Result<ChangeSet, OperationError> {
        let before = self.project.sequences().to_vec();
        let mut after = before.clone();
        mutate(&mut after);
        if before == after {
            return Ok(ChangeSet::default());
        }
        let before_rows = before.iter().map(SequenceRow::of).collect::<Vec<_>>();
        let after_rows = after.iter().map(SequenceRow::of).collect::<Vec<_>>();
        let after_revision = self
            .project_revision()
            .checked_next()
            .map_err(|_| OperationError::new(OperationErrorCode::RevisionOverflow))?;
        let change_set = ChangeSet::timeline_sequences_changed(before_rows, after_rows)?;
        let history_entry = change_set.clone();
        self.project
            .set_sequences_for_command(after, after_revision);
        self.history.push_undo(history_entry);
        Ok(change_set)
    }

    /// Runs one ordinary timeline command INSIDE a held sequence.
    ///
    /// A sequence IS a timeline, and every rule about timelines already exists: a clip
    /// may not overlap another, a locked track refuses edits, a compound may not nest
    /// past the ceiling. Writing a second family of verbs for the inside of a sequence
    /// would be a second copy of those rules, and two copies of a rule are two rules
    /// that can disagree. So this verb presents the held sequence's timeline as the
    /// project's own for exactly one dispatch, runs the SAME handler through the SAME
    /// table, and then reports the result as one registry change.
    ///
    /// Three things make the swap safe:
    ///
    /// * the inner command must be one of [`SEQUENCE_EDIT_COMMANDS`], so a verb that
    ///   edits the project, its media or the registries cannot reach this path;
    /// * the history the inner handler wrote is discarded, because it describes indices
    ///   in a timeline that is not the root one; the single entry written here carries
    ///   the whole sequence, which is what undo needs to restore it;
    /// * the edited registry is validated BEFORE it is installed, so a refused edit
    ///   has not happened rather than being rolled back.
    ///
    /// The change set reported is the registry change, not the inner one. A caller
    /// already knows which clip it asked to add; what it cannot know is that the
    /// document-level truth is "this sequence is different now".
    /// Runs one timeline command at a stated scope.
    ///
    /// [`TimelineScope::Root`] is the project's own timeline: the command goes into the same
    /// dispatch table every root verb uses, and the only thing this adds is the word for
    /// "where".
    ///
    /// [`TimelineScope::Sequence`] swaps that sequence's timeline into the root slot, runs the
    /// SAME table, and swaps it back — so a sequence is edited by the timeline's own rules
    /// rather than by a second set written for sequences. Three things make that safe, and
    /// they are the reason this is one function instead of a door per verb:
    ///
    /// 1. the ROOT timeline is put back whether or not the inner command succeeded, so a
    ///    refusal inside a sequence cannot leave the project pointing at a shot;
    /// 2. the inner command's undo entry and redo stack are DISCARDED and one entry is
    ///    written for the whole scoped edit, so one Cmd+Z undoes "the edit inside the shot"
    ///    rather than "one step of it" with the history pointing into a timeline the undo
    ///    stack does not describe;
    /// 3. the registry is validated AFTER the edit and BEFORE it is installed, so a refused
    ///    edit has not happened at all rather than leaving a document the encoder would
    ///    refuse to save.
    pub(super) fn dispatch_timeline_command(
        &mut self,
        scope: TimelineScope,
        command_id: &str,
        schema_version: u64,
        arguments: Value,
    ) -> Result<ChangeSet, OperationError> {
        match scope {
            TimelineScope::Root => self.dispatch_command(command_id, schema_version, arguments),
            TimelineScope::Sequence(sequence_id) => self.apply_sequence_timeline_command(
                sequence_id,
                command_id,
                schema_version,
                arguments,
            ),
        }
    }

    pub(super) fn apply_timeline_sequences_command(
        &mut self,
        arguments: Value,
    ) -> Result<ChangeSet, OperationError> {
        let arguments: TimelineSequencesCommandArguments = serde_json::from_value(arguments)
            .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
        let inner = arguments.command;
        let descriptor = COMMANDS
            .iter()
            .find(|descriptor| descriptor.id == inner.command_id)
            .ok_or_else(|| OperationError::new(OperationErrorCode::UnknownCommand))?;
        // An absent version means "this build's current one": the inner call is not a
        // client negotiating a schema but this build calling into its own table. A caller
        // that states a version anyway is still held to the descriptor's rule.
        let schema_version = inner.schema_version.unwrap_or(descriptor.schema_version);
        // The JSON door PARSES and then hands over: the resolution of "which timeline" lives
        // in one place, so a surface that reaches this by a different spelling cannot reach
        // a different set of rules.
        self.dispatch_timeline_command(
            TimelineScope::Sequence(arguments.sequence_id),
            &inner.command_id,
            schema_version,
            inner.arguments,
        )
    }

    /// The body of a scoped edit, with its inputs already parsed.
    ///
    /// Split out of the JSON handler above so [`Self::dispatch_timeline_command`] reaches it
    /// without serialising the command back into JSON only to parse it again — a round trip
    /// that could only ever turn one input into a different error.
    fn apply_sequence_timeline_command(
        &mut self,
        sequence_id: crate::SequenceId,
        command_id: &str,
        schema_version: u64,
        arguments: Value,
    ) -> Result<ChangeSet, OperationError> {
        if !SEQUENCE_EDIT_COMMANDS.contains(&command_id) {
            return Err(OperationError::new(
                OperationErrorCode::TimelineSequenceCommandNotAllowed,
            ));
        }
        // One rule for both doors, read from the table rather than restated: a verb whose
        // current version is 2 also accepts 1, because a version 1 call asks for the shape
        // it already publishes. `schema_version` is the resolved one, so an absent inner
        // version arrives here as the current version and passes.
        let descriptor = COMMANDS
            .iter()
            .find(|descriptor| descriptor.id == command_id)
            .ok_or_else(|| OperationError::new(OperationErrorCode::UnknownCommand))?;
        let schema_supported = if descriptor.id == TIMELINE_TRACK_ADD_ID {
            matches!(schema_version, 1 | 2)
        } else {
            schema_version == descriptor.schema_version
        };
        if !schema_supported {
            return Err(OperationError::new(
                OperationErrorCode::UnsupportedCommandSchema,
            ));
        }

        let index = self
            .project
            .sequences()
            .iter()
            .position(|sequence| sequence.id() == sequence_id)
            .ok_or_else(|| OperationError::new(OperationErrorCode::TimelineSequenceNotFound))?;

        let root = self
            .project
            .swap_timeline_for_command(self.project.sequences()[index].timeline().clone());
        let revision = self.project_revision();
        let undo_len = self.history.undo.len();
        let redo = std::mem::take(&mut self.history.redo);

        let outcome = self.dispatch_command(command_id, schema_version, arguments);

        // Read the edited timeline back out and put the root where it belongs, whether
        // or not the inner command succeeded.
        let edited = self.project.swap_timeline_for_command(root);
        self.project.set_revision_for_command(revision);
        self.history.undo.truncate(undo_len);
        self.history.redo = redo;
        let inner_change_set = outcome?;

        if inner_change_set.is_empty() {
            return Ok(inner_change_set);
        }

        let mut after = self.project.sequences().to_vec();
        after[index] = after[index].with_timeline(edited);
        if self.project.validate_sequence_registry(&after).is_err() {
            return Err(OperationError::new(OperationErrorCode::InvalidArguments));
        }

        let before = self.project.sequences().to_vec();
        let before_rows = before.iter().map(SequenceRow::of).collect::<Vec<_>>();
        let after_rows = after.iter().map(SequenceRow::of).collect::<Vec<_>>();
        let after_revision = self
            .project_revision()
            .checked_next()
            .map_err(|_| OperationError::new(OperationErrorCode::RevisionOverflow))?;
        let change_set = ChangeSet::timeline_sequences_changed(before_rows, after_rows)?;
        let history_entry = change_set.clone();
        self.project
            .set_sequences_for_command(after, after_revision);
        self.history.push_undo(history_entry);
        Ok(change_set)
    }

    /// Adds a shader to the project's library.
    pub(super) fn apply_shader_add(
        &mut self,
        arguments: Value,
    ) -> Result<ChangeSet, OperationError> {
        let arguments: ShaderArguments = serde_json::from_value(arguments)
            .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
        let shader = crate::HeldShader::new(arguments.shader_id, arguments.name, arguments.source)
            .ok_or_else(|| OperationError::new(OperationErrorCode::InvalidArguments))?;
        if self.project.shader(shader.id()).is_some()
            || self.project.shaders().len() >= crate::MAX_HELD_SHADERS
        {
            return Err(OperationError::new(OperationErrorCode::InvalidArguments));
        }
        self.apply_shader_registry_change(move |shaders| shaders.push(shader))
    }

    /// Replaces a held shader's name and source.
    pub(super) fn apply_shader_update(
        &mut self,
        arguments: Value,
    ) -> Result<ChangeSet, OperationError> {
        let arguments: ShaderArguments = serde_json::from_value(arguments)
            .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
        let shader = crate::HeldShader::new(arguments.shader_id, arguments.name, arguments.source)
            .ok_or_else(|| OperationError::new(OperationErrorCode::InvalidArguments))?;
        if self.project.shader(shader.id()).is_none() {
            return Err(OperationError::new(OperationErrorCode::ShaderNotFound));
        }
        self.apply_shader_registry_change(move |shaders| {
            if let Some(slot) = shaders.iter_mut().find(|held| held.id() == shader.id()) {
                *slot = shader;
            }
        })
    }

    /// Removes a shader, refusing while any layer still names it.
    pub(super) fn apply_shader_remove(
        &mut self,
        arguments: Value,
    ) -> Result<ChangeSet, OperationError> {
        let arguments: ShaderIdArguments = serde_json::from_value(arguments)
            .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
        let Some(shader) = self.project.shader(arguments.shader_id) else {
            return Err(OperationError::new(OperationErrorCode::ShaderNotFound));
        };
        // Refused while a layer still names it, exactly like a sequence a compound clip
        // draws: a removal that left a dangling reference would be a project that can
        // no longer draw the layer it holds.
        let named = self.project.timeline().tracks().iter().any(|track| {
            track
                .clips()
                .iter()
                .any(|clip| names_shader(clip, shader.name()))
        });
        if named {
            return Err(OperationError::new(OperationErrorCode::ShaderInUse));
        }
        let id = shader.id();
        self.apply_shader_registry_change(move |shaders| shaders.retain(|held| held.id() != id))
    }

    /// Runs a change to the held-shader registry as one undoable edit.
    fn apply_shader_registry_change(
        &mut self,
        mutate: impl FnOnce(&mut Vec<crate::HeldShader>),
    ) -> Result<ChangeSet, OperationError> {
        let before = self.project.shaders().to_vec();
        let mut after = before.clone();
        mutate(&mut after);
        if before == after {
            return Ok(ChangeSet::default());
        }
        let before_rows = before.iter().map(ShaderRow::of).collect::<Vec<_>>();
        let after_rows = after.iter().map(ShaderRow::of).collect::<Vec<_>>();
        let after_revision = self
            .project_revision()
            .checked_next()
            .map_err(|_| OperationError::new(OperationErrorCode::RevisionOverflow))?;
        let change_set = ChangeSet::shaders_changed(before_rows, after_rows)?;
        let history_entry = change_set.clone();
        self.project.set_shaders_for_command(after, after_revision);
        self.history.push_undo(history_entry);
        Ok(change_set)
    }

    pub(super) fn apply_timeline_buses_set(
        &mut self,
        arguments: Value,
    ) -> Result<ChangeSet, OperationError> {
        let arguments: TimelineBusesSetArguments = serde_json::from_value(arguments)
            .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
        let after = arguments.buses;
        let mut seen = std::collections::HashSet::with_capacity(after.len());
        for bus in &after {
            if !bus.is_valid() || !seen.insert(bus.id()) {
                return Err(OperationError::new(OperationErrorCode::InvalidArguments));
            }
        }
        let before = self.project.timeline().buses().to_vec();
        if before == after {
            return Ok(ChangeSet::default());
        }
        // A track may only point at a bus in the NEW set: dropping a bus while a
        // track still feeds it is the state that would fail validation later, so it
        // fails here where the answer is a sentence about buses.
        let ids: std::collections::HashSet<_> = after.iter().map(|bus| bus.id()).collect();
        // Two different refusals, because they mean different things to whoever
        // reads them: a bus the new set would REMOVE while a track still feeds it
        // is in use, and a track pointing at a bus that never existed is a missing
        // channel. Reporting one as the other sends a person looking in the wrong
        // place.
        let current: std::collections::HashSet<_> = before.iter().map(|bus| bus.id()).collect();
        let mut orphaned = false;
        let mut missing = false;
        for track in self.project.timeline().tracks() {
            let Some(bus) = track.state().bus() else {
                continue;
            };
            if ids.contains(&bus) {
                continue;
            }
            if current.contains(&bus) {
                orphaned = true;
            } else {
                missing = true;
            }
        }
        if orphaned {
            return Err(OperationError::new(OperationErrorCode::TimelineBusInUse));
        }
        if missing {
            return Err(OperationError::new(OperationErrorCode::TimelineBusNotFound));
        }
        let after_revision = self
            .project_revision()
            .checked_next()
            .map_err(|_| OperationError::new(OperationErrorCode::RevisionOverflow))?;
        let (change_set, history_entry) =
            timeline_change_sets(ProjectChange::TimelineBusesChanged {
                before,
                after: after.clone(),
            })?;
        self.history
            .undo
            .try_reserve(1)
            .map_err(|_| OperationError::new(OperationErrorCode::HistoryStorageFailure))?;
        self.project.set_buses_for_command(after, after_revision);
        self.history.push_undo(history_entry);
        Ok(change_set)
    }

    pub(super) fn apply_timeline_marker_add(
        &mut self,
        arguments: Value,
    ) -> Result<ChangeSet, OperationError> {
        let arguments: TimelineMarkerAddArguments = serde_json::from_value(arguments)
            .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
        let timeline_time = arguments.timeline_time.into_time()?;
        validate_marker_time(timeline_time)?;
        validate_marker_label(&arguments.label)?;
        if find_timeline_marker(&self.project, arguments.marker_id).is_some() {
            return Err(OperationError::new(
                OperationErrorCode::TimelineMarkerIdAlreadyExists,
            ));
        }
        if self.project.timeline().markers().len() >= MAX_TIMELINE_MARKERS {
            return Err(OperationError::new(
                OperationErrorCode::TimelineLimitExceeded,
            ));
        }
        let marker = TimelineMarkerState {
            marker_id: arguments.marker_id,
            timeline_time,
            label: arguments.label,
        };
        let index =
            marker_insertion_index(&self.project, marker.marker_id, marker.timeline_time, None);
        let after_revision = self
            .project_revision()
            .checked_next()
            .map_err(|_| OperationError::new(OperationErrorCode::RevisionOverflow))?;
        let (change_set, history_entry) =
            timeline_change_sets(ProjectChange::TimelineMarkerAdded {
                marker: marker.clone(),
                index,
            })?;
        self.project
            .try_reserve_timeline_markers(1)
            .map_err(|_| OperationError::new(OperationErrorCode::HistoryStorageFailure))?;
        self.history
            .undo
            .try_reserve(1)
            .map_err(|_| OperationError::new(OperationErrorCode::HistoryStorageFailure))?;

        self.project.insert_timeline_marker_for_command(
            index,
            marker.into_domain(),
            after_revision,
        );
        self.history.push_undo(history_entry);
        Ok(change_set)
    }

    pub(super) fn apply_timeline_marker_move(
        &mut self,
        arguments: Value,
    ) -> Result<ChangeSet, OperationError> {
        let arguments: TimelineMarkerMoveArguments = serde_json::from_value(arguments)
            .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
        let Some(index) = find_timeline_marker(&self.project, arguments.marker_id) else {
            return Err(OperationError::new(
                OperationErrorCode::TimelineMarkerNotFound,
            ));
        };
        let timeline_time = arguments.timeline_time.into_time()?;
        validate_marker_time(timeline_time)?;
        let current = &self.project.timeline().markers()[index];
        if current.timeline_time() == timeline_time {
            return Ok(ChangeSet::default());
        }
        let to_index = marker_insertion_index(
            &self.project,
            arguments.marker_id,
            timeline_time,
            Some(arguments.marker_id),
        );
        let change = ProjectChange::TimelineMarkerMoved {
            marker_id: current.id(),
            label: current.label().to_owned(),
            from_time: current.timeline_time(),
            from_index: index,
            to_time: timeline_time,
            to_index,
        };
        let after_revision = self
            .project_revision()
            .checked_next()
            .map_err(|_| OperationError::new(OperationErrorCode::RevisionOverflow))?;
        let (change_set, history_entry) = timeline_change_sets(change)?;
        self.history
            .undo
            .try_reserve(1)
            .map_err(|_| OperationError::new(OperationErrorCode::HistoryStorageFailure))?;

        self.project.move_timeline_marker_for_command(
            index,
            to_index,
            timeline_time,
            after_revision,
        );
        self.history.push_undo(history_entry);
        Ok(change_set)
    }

    pub(super) fn apply_timeline_marker_rename(
        &mut self,
        arguments: Value,
    ) -> Result<ChangeSet, OperationError> {
        let arguments: TimelineMarkerRenameArguments = serde_json::from_value(arguments)
            .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
        let Some(index) = find_timeline_marker(&self.project, arguments.marker_id) else {
            return Err(OperationError::new(
                OperationErrorCode::TimelineMarkerNotFound,
            ));
        };
        let current = &self.project.timeline().markers()[index];
        if current.label() == arguments.label {
            return Ok(ChangeSet::default());
        }
        validate_marker_label(&arguments.label)?;
        let change = ProjectChange::TimelineMarkerRenamed {
            marker_id: current.id(),
            time: current.timeline_time(),
            before_label: current.label().to_owned(),
            after_label: arguments.label.clone(),
        };
        let after_revision = self
            .project_revision()
            .checked_next()
            .map_err(|_| OperationError::new(OperationErrorCode::RevisionOverflow))?;
        let (change_set, history_entry) = timeline_change_sets(change)?;
        self.history
            .undo
            .try_reserve(1)
            .map_err(|_| OperationError::new(OperationErrorCode::HistoryStorageFailure))?;

        self.project.replace_timeline_marker_for_command(
            index,
            current.clone().with_label_for_command(arguments.label),
            after_revision,
        );
        self.history.push_undo(history_entry);
        Ok(change_set)
    }

    pub(super) fn apply_timeline_marker_delete(
        &mut self,
        arguments: Value,
    ) -> Result<ChangeSet, OperationError> {
        let arguments: TimelineMarkerDeleteArguments = serde_json::from_value(arguments)
            .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
        let Some(index) = find_timeline_marker(&self.project, arguments.marker_id) else {
            return Err(OperationError::new(
                OperationErrorCode::TimelineMarkerNotFound,
            ));
        };
        let marker = TimelineMarkerState::from(&self.project.timeline().markers()[index]);
        let after_revision = self
            .project_revision()
            .checked_next()
            .map_err(|_| OperationError::new(OperationErrorCode::RevisionOverflow))?;
        let (change_set, history_entry) =
            timeline_change_sets(ProjectChange::TimelineMarkerDeleted { marker, index })?;
        self.history
            .undo
            .try_reserve(1)
            .map_err(|_| OperationError::new(OperationErrorCode::HistoryStorageFailure))?;

        self.project
            .remove_timeline_marker_for_command(index, after_revision);
        self.history.push_undo(history_entry);
        Ok(change_set)
    }

    pub(super) fn apply_timeline_captions_import(
        &mut self,
        arguments: Value,
    ) -> Result<ChangeSet, OperationError> {
        let arguments: TimelineCaptionsImportArguments = serde_json::from_value(arguments)
            .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
        if arguments.clips.is_empty()
            || arguments.clips.len() > crate::subtitle_io::MAX_IMPORTED_CAPTIONS
        {
            return Err(OperationError::new(
                OperationErrorCode::TimelineLimitExceeded,
            ));
        }
        let tracks = self.project.timeline().tracks();
        if tracks.iter().any(|track| track.id() == arguments.track_id) {
            return Err(OperationError::new(
                OperationErrorCode::TimelineTrackIdAlreadyExists,
            ));
        }
        if tracks.len() >= crate::MAX_TIMELINE_TRACKS {
            return Err(OperationError::new(
                OperationErrorCode::TimelineLimitExceeded,
            ));
        }
        let current_clip_count = timeline_clip_count(&self.project)
            .ok_or_else(|| OperationError::new(OperationErrorCode::TimelineLimitExceeded))?;
        if current_clip_count
            .checked_add(arguments.clips.len())
            .is_none_or(|count| count > crate::MAX_TIMELINE_CLIPS)
        {
            return Err(OperationError::new(
                OperationErrorCode::TimelineLimitExceeded,
            ));
        }

        let mut clip_ids = HashSet::new();
        clip_ids
            .try_reserve(arguments.clips.len())
            .map_err(|_| OperationError::new(OperationErrorCode::HistoryStorageFailure))?;
        for clip in &arguments.clips {
            if find_timeline_clip(&self.project, clip.clip_id).is_some()
                || !clip_ids.insert(clip.clip_id)
            {
                return Err(OperationError::new(
                    OperationErrorCode::TimelineClipIdAlreadyExists,
                ));
            }
        }
        validate_track_states(&self.project, TrackKind::Caption, &arguments.clips)?;

        let index = tracks.len();
        let after_revision = self
            .project_revision()
            .checked_next()
            .map_err(|_| OperationError::new(OperationErrorCode::RevisionOverflow))?;
        let (change_set, history_entry) =
            timeline_change_sets(ProjectChange::TimelineCaptionTrackAdded {
                track_id: arguments.track_id,
                index,
                clips: arguments.clips.clone(),
            })?;
        self.project
            .try_reserve_timeline_tracks(1)
            .map_err(|_| OperationError::new(OperationErrorCode::HistoryStorageFailure))?;
        self.history
            .undo
            .try_reserve(1)
            .map_err(|_| OperationError::new(OperationErrorCode::HistoryStorageFailure))?;

        let mut domain_clips = Vec::new();
        domain_clips
            .try_reserve(arguments.clips.len())
            .map_err(|_| OperationError::new(OperationErrorCode::HistoryStorageFailure))?;
        domain_clips.extend(
            arguments
                .clips
                .into_iter()
                .map(TimelineClipState::into_domain),
        );
        let track = TimelineTrack::from_parts_for_codec(
            arguments.track_id,
            TrackKind::Caption,
            domain_clips,
        );
        self.project
            .insert_timeline_track_for_command(index, track, after_revision);
        self.history.push_undo(history_entry);
        Ok(change_set)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TimelineMasterSetArguments {
    master: crate::MasterBus,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TimelineBusesSetArguments {
    buses: Vec<crate::AudioBus>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TimelineSequenceSetCanvasArguments {
    // The outer option records key presence; the inner option represents clearing.
    #[serde(default, deserialize_with = "deserialize_nullable_field")]
    sequence_canvas: Option<Option<crate::SequenceCanvas>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TimelineSequenceSetShutterArguments {
    /// Parts per ten thousand of one frame interval.
    fraction_basis_points: u16,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TimelineSequenceSetFrameRateArguments {
    // The outer option records key presence; the inner option represents clearing.
    #[serde(default, deserialize_with = "deserialize_nullable_field")]
    sequence_frame_rate: Option<Option<RationalRate>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TimelineTrackAddArguments {
    track_id: TrackId,
    kind: TrackKind,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TimelineCaptionsImportArguments {
    track_id: TrackId,
    #[serde(deserialize_with = "deserialize_caption_clips")]
    clips: Vec<TimelineClipState>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TimelineClipDuckArguments {
    track_id: TrackId,
    clip_id: ClipId,
    voice_track_id: TrackId,
    duck_millidecibels: i32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TimelineTrackRemoveArguments {
    track_id: TrackId,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TimelineTrackSetStateArguments {
    track_id: TrackId,
    state: TrackState,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TimelineSourceRangeArguments {
    start: RationalTimeArguments,
    duration: RationalTimeArguments,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TimelineClipInsertArguments {
    clip_id: ClipId,
    track_id: TrackId,
    #[serde(deserialize_with = "deserialize_canonical_media_id")]
    media_id: MediaId,
    timeline_start: RationalTimeArguments,
    source_range: TimelineSourceRangeArguments,
    #[serde(default)]
    mode: TimelineEditMode,
    /// Only read by `mode: overwrite` when the new span lands strictly inside one
    /// existing clip. The head keeps the original id and the tail takes this one,
    /// mirroring `timeline.clip.split`'s caller-supplied `new_clip_id`.
    #[serde(default)]
    overwrite_split_clip_id: Option<ClipId>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TimelineClipInsertContentArguments {
    clip_id: ClipId,
    track_id: TrackId,
    timeline_start: RationalTimeArguments,
    timeline_duration: RationalTimeArguments,
    content: ClipContent,
    settings: ClipSettings,
}

/// One command call, with the version optional.
///
/// [`CommandCall`] is also the transaction payload, where a version is mandatory because
/// a client is naming a schema it was written against. Here the caller is this build
/// calling its own table, so leaving the version out means "current" and stating one is
/// still checked.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ScopedCommandCall {
    command_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    schema_version: Option<u64>,
    arguments: Value,
}

/// One timeline command, scoped to a held sequence rather than the root timeline.
///
/// The inner call is a whole [`CommandCall`], because the point of this verb is that
/// the set of editable commands is the timeline's own set: a new edit verb becomes
/// usable inside a sequence the day it exists, and no second copy of its rules is
/// written. Which verbs are allowed is [`SEQUENCE_EDIT_COMMANDS`], checked in the
/// handler so the list is one place rather than a second dispatch table.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TimelineSequencesCommandArguments {
    sequence_id: crate::SequenceId,
    command: ScopedCommandCall,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TimelineSequencesCreateArguments {
    sequence_id: crate::SequenceId,
    name: String,
    frame_rate: RationalRate,
    canvas: SequenceCanvas,
}

/// Whether a clip names a shader, which is what a removal has to look through.
///
/// The NAME is compared rather than an id, because that is what a layer stores: a
/// reference is resolved against the project's library by name, so a layer draws
/// whichever shader last carried that name.
fn names_shader(clip: &crate::TimelineClip, name: &str) -> bool {
    match clip.settings() {
        crate::ClipSettings::Visual(settings) => settings
            .shader
            .as_ref()
            .is_some_and(|shader| shader.name == name),
        crate::ClipSettings::Audio(_) => false,
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ShaderArguments {
    shader_id: crate::ShaderId,
    name: String,
    source: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ShaderIdArguments {
    shader_id: crate::ShaderId,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TimelineSequencesRemoveArguments {
    sequence_id: crate::SequenceId,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TimelineSequencesRenameArguments {
    sequence_id: crate::SequenceId,
    name: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TimelineClipUpdateArguments {
    clip_id: ClipId,
    timeline_duration: RationalTimeArguments,
    content: ClipContent,
    settings: ClipSettings,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TimelineClipMoveArguments {
    clip_id: ClipId,
    track_id: TrackId,
    timeline_start: RationalTimeArguments,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TimelineClipsMoveArguments {
    track_id: TrackId,
    clip_ids: Vec<ClipId>,
    delta: RationalTimeArguments,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TimelineClipsLinkArguments {
    clip_ids: Vec<ClipId>,
    /// Join an existing group instead of minting a new one.
    #[serde(default)]
    link: Option<crate::LinkId>,
    /// Take the named clips out of whatever group they are in.
    #[serde(default)]
    unlink: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TimelineClipDeleteArguments {
    clip_id: ClipId,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TimelineClipTrimArguments {
    clip_id: ClipId,
    edge: TimelineTrimEdge,
    timeline_time: RationalTimeArguments,
    /// Trim the clip's end and pull every later clip on the track with it, so
    /// shortening closes the gap instead of leaving one. Absent or false keeps the
    /// plain trim meaning. Start-edge ripple is refused: it has two defensible
    /// meanings and choosing one silently would be a product decision.
    #[serde(default)]
    ripple: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TimelineClipResizeArguments {
    clip_id: ClipId,
    edge: TimelineTrimEdge,
    timeline_time: RationalTimeArguments,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TimelineClipSlipArguments {
    clip_id: ClipId,
    /// How far to move the clip's source window, in timeline units. Positive takes
    /// later source material, negative takes earlier material; the clip's timeline
    /// span never changes.
    delta: RationalTimeArguments,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TimelineTrackMoveArguments {
    track_id: TrackId,
    /// Where the track should end up. Tracks above it shift down and tracks below
    /// shift up; the ids and contents never change.
    to_index: usize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TimelineClipSlideArguments {
    clip_id: ClipId,
    /// How far the clip moves in time. Its duration and source never change; the
    /// clip before it gives up or gains that much at its end, and the clip after it
    /// does the same at its start, so the track stays gapless.
    delta: RationalTimeArguments,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TimelineClipRollArguments {
    /// The left-hand clip of the boundary. The clip that follows it on the same
    /// track must be exactly adjacent, or there is no boundary to roll.
    clip_id: ClipId,
    /// How far the boundary moves: positive shortens the left clip and lengthens
    /// the right one, negative does the opposite.
    delta: RationalTimeArguments,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TimelineClipSplitArguments {
    clip_id: ClipId,
    new_clip_id: ClipId,
    timeline_time: RationalTimeArguments,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TimelineMarkerAddArguments {
    marker_id: MarkerId,
    timeline_time: RationalTimeArguments,
    label: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TimelineMarkerMoveArguments {
    marker_id: MarkerId,
    timeline_time: RationalTimeArguments,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TimelineMarkerRenameArguments {
    marker_id: MarkerId,
    label: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TimelineMarkerDeleteArguments {
    marker_id: MarkerId,
}

#[derive(Clone, Copy)]
pub(super) struct TimelineSnapCandidate {
    time: RationalTime,
    target_kind: TimelineSnapTargetKind,
    track_index: usize,
    clip_index: usize,
    marker_index: usize,
    target_track_id: Option<TrackId>,
    target_clip_id: Option<ClipId>,
    target_marker_id: Option<MarkerId>,
}

#[derive(Clone, Copy)]
pub(super) struct TimelineSnapChoice {
    candidate: TimelineSnapCandidate,
    distance: RationalTime,
    moving_anchor: TimelineSnapMovingAnchor,
    resolved_target_time: RationalTime,
}

pub(super) fn deserialize_nullable_field<'de, D, T>(
    deserializer: D,
) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer).map(Some)
}

pub(super) fn deserialize_caption_clips<'de, D>(
    deserializer: D,
) -> Result<Vec<TimelineClipState>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    crate::media::deserialize_limited_vec(
        deserializer,
        crate::subtitle_io::MAX_IMPORTED_CAPTIONS,
        "caption clips",
    )
}

impl TimelineEditMode {
    fn is_insert(&self) -> bool {
        matches!(self, Self::Insert)
    }

    /// The wire spelling used by the command arguments.
    pub fn as_wire(&self) -> &'static str {
        match self {
            Self::Insert => "insert",
            Self::Overwrite => "overwrite",
        }
    }

    /// Parses the wire spelling a client sends; anything else is not a mode.
    pub fn parse_wire(value: &str) -> Option<Self> {
        match value {
            "insert" => Some(Self::Insert),
            "overwrite" => Some(Self::Overwrite),
            _ => None,
        }
    }
}

impl TimelineClipInsertArguments {
    fn into_clip_state(self, track_kind: TrackKind) -> Result<TimelineClipState, OperationError> {
        let start = self.source_range.start.into_time()?;
        let duration = self.source_range.duration.into_time()?;
        let source_range = TimeRange::new(start, duration)
            .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
        Ok(TimelineClipState {
            clip_id: self.clip_id,
            timeline_start: self.timeline_start.into_time()?,
            timeline_duration: duration,
            content: ClipContent::Media {
                media_id: self.media_id,
                source_range,
                playback_rate: RationalRate::ONE,
                reversed: false,
                frozen: false,
            },
            settings: ClipSettings::default_for(track_kind),
            link: None,
        })
    }
}

impl TimelineClipInsertContentArguments {
    fn into_clip_state(self) -> Result<TimelineClipState, OperationError> {
        Ok(TimelineClipState {
            clip_id: self.clip_id,
            timeline_start: self.timeline_start.into_time()?,
            timeline_duration: self.timeline_duration.into_time()?,
            content: self.content,
            settings: self.settings,
            link: None,
        })
    }
}

pub(super) fn timeline_snap_distance(
    left: RationalTime,
    right: RationalTime,
) -> Result<RationalTime, OperationError> {
    let delta = left
        .checked_sub(right)
        .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
    if delta.is_negative() {
        RationalTime::ZERO
            .checked_sub(delta)
            .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))
    } else {
        Ok(delta)
    }
}

pub(super) fn timeline_snap_choice_order(
    left: TimelineSnapChoice,
    right: TimelineSnapChoice,
) -> Ordering {
    (
        left.distance,
        left.candidate.time,
        timeline_snap_anchor_priority(left.moving_anchor),
        timeline_snap_source_priority(left.candidate.target_kind),
        left.candidate.track_index,
        left.candidate.clip_index,
        timeline_snap_boundary_priority(left.candidate.target_kind),
        left.candidate.marker_index,
    )
        .cmp(&(
            right.distance,
            right.candidate.time,
            timeline_snap_anchor_priority(right.moving_anchor),
            timeline_snap_source_priority(right.candidate.target_kind),
            right.candidate.track_index,
            right.candidate.clip_index,
            timeline_snap_boundary_priority(right.candidate.target_kind),
            right.candidate.marker_index,
        ))
}

pub(super) fn timeline_snap_anchor_priority(anchor: TimelineSnapMovingAnchor) -> u8 {
    match anchor {
        TimelineSnapMovingAnchor::Start => 0,
        TimelineSnapMovingAnchor::End => 1,
        TimelineSnapMovingAnchor::None => 2,
    }
}

pub(super) fn timeline_snap_source_priority(target_kind: TimelineSnapTargetKind) -> u8 {
    match target_kind {
        TimelineSnapTargetKind::TimelineZero => 0,
        TimelineSnapTargetKind::ClipStart | TimelineSnapTargetKind::ClipEnd => 1,
        TimelineSnapTargetKind::Marker => 2,
        TimelineSnapTargetKind::None => 3,
    }
}

pub(super) fn timeline_snap_boundary_priority(target_kind: TimelineSnapTargetKind) -> u8 {
    match target_kind {
        TimelineSnapTargetKind::ClipStart => 0,
        TimelineSnapTargetKind::ClipEnd => 1,
        TimelineSnapTargetKind::TimelineZero
        | TimelineSnapTargetKind::Marker
        | TimelineSnapTargetKind::None => 0,
    }
}

pub(super) fn resolve_timeline_snap_with_markers(
    project: &ProjectDocument,
    active_clip_id: ClipId,
    mode: TimelineSnapMode,
    raw_target_time: RationalTime,
    marker_aware: bool,
) -> Result<TimelineSnapResult, OperationError> {
    // Dragging is a coarse gesture: a quarter second gives the pointer enough
    // room to catch an edge without making deliberate off-snap placement hard.
    let threshold = RationalTime::new(1, 4)
        .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
    let (active_track_index, active_clip_index) = find_timeline_clip(project, active_clip_id)
        .ok_or_else(|| OperationError::new(OperationErrorCode::TimelineClipNotFound))?;
    let moving_anchors = match mode {
        TimelineSnapMode::Move { duration } => [
            (TimelineSnapMovingAnchor::Start, raw_target_time),
            (
                TimelineSnapMovingAnchor::End,
                raw_target_time
                    .checked_add(duration)
                    .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?,
            ),
        ],
        TimelineSnapMode::Trim { edge } => {
            [(
                match edge {
                    TimelineTrimEdge::Start => TimelineSnapMovingAnchor::Start,
                    TimelineTrimEdge::End => TimelineSnapMovingAnchor::End,
                },
                raw_target_time,
            ); 2]
        }
    };
    let anchor_count = match mode {
        TimelineSnapMode::Move { .. } => 2,
        TimelineSnapMode::Trim { .. } => 1,
    };

    let mut best = None;
    let timeline_zero = TimelineSnapCandidate {
        time: RationalTime::ZERO,
        target_kind: TimelineSnapTargetKind::TimelineZero,
        track_index: 0,
        clip_index: 0,
        marker_index: 0,
        target_track_id: None,
        target_clip_id: None,
        target_marker_id: None,
    };
    for &(moving_anchor, anchor_time) in moving_anchors.iter().take(anchor_count) {
        consider_timeline_snap_candidate(
            &mut best,
            timeline_zero,
            moving_anchor,
            anchor_time,
            raw_target_time,
            threshold,
        )?;
    }

    for (track_index, track) in project.timeline().tracks().iter().enumerate() {
        for (clip_index, clip) in track.clips().iter().enumerate() {
            if track_index == active_track_index
                && clip_index == active_clip_index
                && clip.id() == active_clip_id
            {
                continue;
            }
            let boundaries = [
                (TimelineSnapTargetKind::ClipStart, clip.timeline_start()),
                (
                    TimelineSnapTargetKind::ClipEnd,
                    clip.timeline_start()
                        .checked_add(clip.timeline_duration())
                        .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?,
                ),
            ];
            for (target_kind, time) in boundaries {
                let candidate = TimelineSnapCandidate {
                    time,
                    target_kind,
                    track_index,
                    clip_index,
                    marker_index: 0,
                    target_track_id: Some(track.id()),
                    target_clip_id: Some(clip.id()),
                    target_marker_id: None,
                };
                for &(moving_anchor, anchor_time) in moving_anchors.iter().take(anchor_count) {
                    consider_timeline_snap_candidate(
                        &mut best,
                        candidate,
                        moving_anchor,
                        anchor_time,
                        raw_target_time,
                        threshold,
                    )?;
                }
            }
        }
    }

    if marker_aware {
        for (marker_index, marker) in project.timeline().markers().iter().enumerate() {
            let candidate = TimelineSnapCandidate {
                time: marker.timeline_time(),
                target_kind: TimelineSnapTargetKind::Marker,
                track_index: 0,
                clip_index: 0,
                marker_index,
                target_track_id: None,
                target_clip_id: None,
                target_marker_id: Some(marker.id()),
            };
            for &(moving_anchor, anchor_time) in moving_anchors.iter().take(anchor_count) {
                consider_timeline_snap_candidate(
                    &mut best,
                    candidate,
                    moving_anchor,
                    anchor_time,
                    raw_target_time,
                    threshold,
                )?;
            }
        }
    }

    let Some(choice) = best else {
        return Ok(TimelineSnapResult {
            raw_target_time,
            resolved_target_time: raw_target_time,
            snapped: false,
            moving_anchor: TimelineSnapMovingAnchor::None,
            target_kind: TimelineSnapTargetKind::None,
            target_time: raw_target_time,
            target_track_id: None,
            target_clip_id: None,
            target_marker_id: None,
        });
    };

    let resolved_target_time = match mode {
        TimelineSnapMode::Move { .. } => choice.resolved_target_time,
        TimelineSnapMode::Trim { .. } => choice.candidate.time,
    };
    Ok(TimelineSnapResult {
        raw_target_time,
        resolved_target_time,
        snapped: true,
        moving_anchor: choice.moving_anchor,
        target_kind: choice.candidate.target_kind,
        target_time: choice.candidate.time,
        target_track_id: choice.candidate.target_track_id,
        target_clip_id: choice.candidate.target_clip_id,
        target_marker_id: choice.candidate.target_marker_id,
    })
}

pub(super) fn consider_timeline_snap_candidate(
    best: &mut Option<TimelineSnapChoice>,
    candidate: TimelineSnapCandidate,
    moving_anchor: TimelineSnapMovingAnchor,
    anchor_time: RationalTime,
    raw_target_time: RationalTime,
    threshold: RationalTime,
) -> Result<(), OperationError> {
    let distance = timeline_snap_distance(anchor_time, candidate.time)?;
    if distance > threshold {
        return Ok(());
    }
    let adjustment = candidate
        .time
        .checked_sub(anchor_time)
        .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
    let resolved_target_time = raw_target_time
        .checked_add(adjustment)
        .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
    let choice = TimelineSnapChoice {
        candidate,
        distance,
        moving_anchor,
        resolved_target_time,
    };
    if best.is_none_or(|current| timeline_snap_choice_order(choice, current) == Ordering::Less) {
        *best = Some(choice);
    }
    Ok(())
}

pub(super) fn timeline_change_sets(
    change: ProjectChange,
) -> Result<(ChangeSet, ChangeSet), OperationError> {
    let mut result_changes = Vec::new();
    result_changes
        .try_reserve(1)
        .map_err(|_| OperationError::new(OperationErrorCode::HistoryStorageFailure))?;
    let mut history_changes = Vec::new();
    history_changes
        .try_reserve(1)
        .map_err(|_| OperationError::new(OperationErrorCode::HistoryStorageFailure))?;
    history_changes.push(change.clone());
    result_changes.push(change);
    Ok((
        ChangeSet {
            changes: result_changes,
            ripple_history_guard: None,
            portable_history: None,
        },
        ChangeSet {
            changes: history_changes,
            ripple_history_guard: None,
            portable_history: None,
        },
    ))
}

/// Reconstructs the clip list before a ripple trim from the list after it.
///
/// It returns a `Result` rather than skipping a failed subtraction: a silent skip
/// would put a wrong pre-state into the history entry, and undo would then restore
/// something the project never contained.
pub(super) fn states_before_ripple(
    after: &[TimelineClipState],
    index: usize,
    before: &TimelineClipState,
) -> Result<Vec<TimelineClipState>, OperationError> {
    let mut states = after.to_vec();
    let Some(current) = states.get(index) else {
        return Err(OperationError::new(OperationErrorCode::InvalidArguments));
    };
    // The trimmed clip's own duration change is the delta the others moved by.
    let delta = timeline_clip_end(current)?
        .checked_sub(timeline_clip_end(before)?)
        .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
    for state in states.iter_mut().skip(index + 1) {
        state.timeline_start = state
            .timeline_start
            .checked_sub(delta)
            .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
    }
    states[index] = before.clone();
    Ok(states)
}

pub(super) fn history_conflict() -> OperationError {
    OperationError::new(OperationErrorCode::HistoryConflict)
}

pub(super) fn timeline_clip_end(clip: &TimelineClipState) -> Result<RationalTime, OperationError> {
    clip.timeline_start
        .checked_add(clip.timeline_duration)
        .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))
}

/// One clip trimmed so the given edge lands at `edge_time`.
///
/// The arithmetic is the tracing of `apply_timeline_clip_trim` done ONCE, so a
/// linked trim and a plain trim move a member's content, keyframes, fades and
/// transitions the same way. It refuses what the plain trim refuses: a start edge
/// at or past the end, an end edge at or before the start, and a source too short
/// to reach the requested time.
pub(super) fn trimmed_to_edge(
    state: &TimelineClipState,
    edge: TimelineTrimEdge,
    edge_time: RationalTime,
) -> Result<TimelineClipState, OperationError> {
    let timeline_end = timeline_clip_end(state)?;
    match edge {
        TimelineTrimEdge::Start => {
            if edge_time.is_negative() || edge_time >= timeline_end {
                return Err(OperationError::new(OperationErrorCode::InvalidArguments));
            }
            let delta = edge_time
                .checked_sub(state.timeline_start)
                .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
            let duration = timeline_end
                .checked_sub(edge_time)
                .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
            Ok(TimelineClipState {
                timeline_start: edge_time,
                ..state.clone().recut(
                    delta,
                    duration,
                    trim_content_start(&state.content, delta, duration)?,
                    true,
                    true,
                )
            })
        }
        TimelineTrimEdge::End => {
            if edge_time <= state.timeline_start {
                return Err(OperationError::new(OperationErrorCode::InvalidArguments));
            }
            let duration = edge_time
                .checked_sub(state.timeline_start)
                .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
            Ok(state.reflowed(duration, trim_content_end(&state.content, duration)?))
        }
    }
}

pub(super) fn track_states(
    project: &ProjectDocument,
    track_index: usize,
) -> Result<Vec<TimelineClipState>, OperationError> {
    let clips = project.timeline().tracks()[track_index].clips();
    let mut states = Vec::new();
    states
        .try_reserve(clips.len())
        .map_err(|_| OperationError::new(OperationErrorCode::HistoryStorageFailure))?;
    states.extend(clips.iter().map(TimelineClipState::from));
    Ok(states)
}

pub(super) fn states_into_domain(
    states: Vec<TimelineClipState>,
) -> Result<Vec<TimelineClip>, OperationError> {
    let mut clips = Vec::new();
    clips
        .try_reserve(states.len())
        .map_err(|_| OperationError::new(OperationErrorCode::HistoryStorageFailure))?;
    clips.extend(states.into_iter().map(TimelineClipState::into_domain));
    Ok(clips)
}

pub(super) fn timeline_states_fingerprint(states: &[TimelineClipState]) -> u64 {
    let bytes = serde_json::to_vec(states).expect("timeline state serialization is infallible");
    bytes
        .iter()
        .fold(14_695_981_039_346_656_037_u64, |hash, byte| {
            hash.wrapping_mul(1_099_511_628_211)
                .wrapping_add(u64::from(*byte))
        })
}

pub(super) fn validate_track_states(
    project: &ProjectDocument,
    track_kind: TrackKind,
    states: &[TimelineClipState],
) -> Result<(), OperationError> {
    let mut previous_start = None;
    let mut previous_end = None;
    for state in states {
        let end = validate_clip_state(project, track_kind, state)?;
        if previous_start.is_some_and(|start| state.timeline_start <= start)
            || previous_end.is_some_and(|previous| state.timeline_start < previous)
        {
            return Err(OperationError::new(OperationErrorCode::TimelineOverlap));
        }
        previous_start = Some(state.timeline_start);
        previous_end = Some(end);
    }
    Ok(())
}

pub(super) fn stage_track_history_change(
    project: &ProjectDocument,
    track_id: TrackId,
    kind: TrackKind,
    state: TrackState,
    index: usize,
    reverse: bool,
    was_added: bool,
) -> Result<(StagedHistoryChange, ChangeSet), OperationError> {
    let remove = reverse == was_added;
    if remove {
        ensure_empty_track_at(project, track_id, kind, state.clone(), index)?;
        Ok((
            StagedHistoryChange::RemoveTimelineTrack { index },
            ChangeSet::try_single(ProjectChange::TimelineTrackRemoved {
                track_id,
                track_kind: kind,
                track_state: state,
                index,
            })?,
        ))
    } else {
        ensure_track_insertable_for_history(project, track_id, index)?;
        Ok((
            StagedHistoryChange::InsertTimelineTrack {
                track_id,
                kind,
                state: state.clone(),
                index,
            },
            ChangeSet::try_single(ProjectChange::TimelineTrackAdded {
                track_id,
                track_kind: kind,
                track_state: state,
                index,
            })?,
        ))
    }
}

pub(super) fn stage_caption_track_history_change(
    project: &ProjectDocument,
    track_id: TrackId,
    index: usize,
    clips: &[TimelineClipState],
    reverse: bool,
    was_added: bool,
) -> Result<(StagedHistoryChange, ChangeSet), OperationError> {
    let remove = reverse == was_added;
    let mut domain_clips = Vec::new();
    domain_clips
        .try_reserve(clips.len())
        .map_err(|_| OperationError::new(OperationErrorCode::HistoryStorageFailure))?;
    domain_clips.extend(clips.iter().cloned().map(TimelineClipState::into_domain));
    let track = TimelineTrack::from_parts_for_codec(track_id, TrackKind::Caption, domain_clips);

    if remove {
        if project.timeline().tracks().get(index) != Some(&track) {
            return Err(history_conflict());
        }
        let change = if was_added {
            ProjectChange::TimelineCaptionTrackRemoved {
                track_id,
                index,
                clips: clips.to_vec(),
            }
        } else {
            ProjectChange::TimelineCaptionTrackAdded {
                track_id,
                index,
                clips: clips.to_vec(),
            }
        };
        Ok((
            StagedHistoryChange::RemoveTimelineTrack { index },
            ChangeSet::try_single(change)?,
        ))
    } else {
        let tracks = project.timeline().tracks();
        if index > tracks.len()
            || tracks.len() >= crate::MAX_TIMELINE_TRACKS
            || tracks.iter().any(|candidate| candidate.id() == track_id)
            || clips
                .iter()
                .any(|clip| find_timeline_clip(project, clip.clip_id).is_some())
        {
            return Err(history_conflict());
        }
        let existing_count = timeline_clip_count(project).ok_or_else(history_conflict)?;
        if existing_count
            .checked_add(clips.len())
            .is_none_or(|count| count > crate::MAX_TIMELINE_CLIPS)
        {
            return Err(history_conflict());
        }
        validate_track_states(project, TrackKind::Caption, clips)
            .map_err(|_| history_conflict())?;
        let change = if was_added {
            ProjectChange::TimelineCaptionTrackAdded {
                track_id,
                index,
                clips: clips.to_vec(),
            }
        } else {
            ProjectChange::TimelineCaptionTrackRemoved {
                track_id,
                index,
                clips: clips.to_vec(),
            }
        };
        Ok((
            StagedHistoryChange::InsertCaptionTrack { track, index },
            ChangeSet::try_single(change)?,
        ))
    }
}

pub(super) fn ensure_empty_track_at(
    project: &ProjectDocument,
    track_id: TrackId,
    kind: TrackKind,
    state: TrackState,
    index: usize,
) -> Result<(), OperationError> {
    match project.timeline().tracks().get(index) {
        Some(track)
            if track.id() == track_id
                && track.kind() == kind
                && track.state() == &state
                && track.clips().is_empty() =>
        {
            Ok(())
        }
        _ => Err(history_conflict()),
    }
}

pub(super) fn stage_track_state_history_change(
    project: &ProjectDocument,
    track_id: TrackId,
    before: TrackState,
    after: TrackState,
    reverse: bool,
) -> Result<(StagedHistoryChange, ChangeSet), OperationError> {
    let track_index = find_timeline_track_index(project, track_id).ok_or_else(history_conflict)?;
    let current = project.timeline().tracks()[track_index].state();
    let (expected, target) = if reverse {
        (after, before)
    } else {
        (before, after)
    };
    if current != &expected {
        return Err(history_conflict());
    }
    Ok((
        StagedHistoryChange::SetTimelineTrackState {
            track_index,
            state: target.clone(),
        },
        ChangeSet::try_single(ProjectChange::TimelineTrackStateChanged {
            track_id,
            before: expected,
            after: target,
        })?,
    ))
}

pub(super) fn ensure_track_insertable_for_history(
    project: &ProjectDocument,
    track_id: TrackId,
    index: usize,
) -> Result<(), OperationError> {
    let tracks = project.timeline().tracks();
    if index > tracks.len()
        || tracks.len() >= crate::MAX_TIMELINE_TRACKS
        || tracks.iter().any(|track| track.id() == track_id)
    {
        Err(history_conflict())
    } else {
        Ok(())
    }
}

pub(super) fn stage_clip_history_change(
    project: &ProjectDocument,
    track_id: TrackId,
    index: usize,
    clip: &TimelineClipState,
    reverse: bool,
    was_inserted: bool,
) -> Result<(StagedHistoryChange, ChangeSet), OperationError> {
    let remove = reverse == was_inserted;
    if remove {
        let track_index = ensure_clip_matches_at(project, track_id, index, clip)?;
        Ok((
            StagedHistoryChange::RemoveTimelineClip { track_index, index },
            ChangeSet::try_single(ProjectChange::TimelineClipDeleted {
                track_id,
                index,
                clip: clip.clone(),
            })?,
        ))
    } else {
        let track_index = ensure_clip_insertable_at(project, track_id, index, clip)?;
        Ok((
            StagedHistoryChange::InsertTimelineClip {
                track_index,
                index,
                clip: clip.clone(),
            },
            ChangeSet::try_single(ProjectChange::TimelineClipInserted {
                track_id,
                index,
                clip: clip.clone(),
            })?,
        ))
    }
}

pub(super) fn ensure_clip_matches_at(
    project: &ProjectDocument,
    track_id: TrackId,
    index: usize,
    expected: &TimelineClipState,
) -> Result<usize, OperationError> {
    let track_index = find_timeline_track_index(project, track_id).ok_or_else(history_conflict)?;
    let Some(clip) = project.timeline().tracks()[track_index].clips().get(index) else {
        return Err(history_conflict());
    };
    if &TimelineClipState::from(clip) == expected {
        Ok(track_index)
    } else {
        Err(history_conflict())
    }
}

pub(super) fn stage_clip_trim_history_change(
    project: &ProjectDocument,
    track_id: TrackId,
    index: usize,
    before: &TimelineClipState,
    after: &TimelineClipState,
    reverse: bool,
) -> Result<(StagedHistoryChange, ChangeSet), OperationError> {
    let (expected, target) = if reverse {
        (after, before)
    } else {
        (before, after)
    };
    let track_index = ensure_clip_matches_at(project, track_id, index, expected)?;
    let track = &project.timeline().tracks()[track_index];
    let mut states = track_states(project, track_index).map_err(|_| history_conflict())?;
    states[index] = target.clone();
    validate_track_states(project, track.kind(), &states).map_err(|_| history_conflict())?;
    Ok((
        StagedHistoryChange::ReplaceTimelineClip {
            track_index,
            index,
            clip: target.clone(),
        },
        ChangeSet::try_single(ProjectChange::TimelineClipTrimmed {
            track_id,
            index,
            before: expected.clone(),
            after: target.clone(),
        })?,
    ))
}

pub(super) fn stage_clip_update_history_change(
    project: &ProjectDocument,
    track_id: TrackId,
    index: usize,
    before: &TimelineClipState,
    after: &TimelineClipState,
    reverse: bool,
) -> Result<(StagedHistoryChange, ChangeSet), OperationError> {
    let (expected, target) = if reverse {
        (after, before)
    } else {
        (before, after)
    };
    let track_index = ensure_clip_matches_at(project, track_id, index, expected)?;
    let track = &project.timeline().tracks()[track_index];
    let mut states = track_states(project, track_index).map_err(|_| history_conflict())?;
    states[index] = target.clone();
    validate_track_states(project, track.kind(), &states).map_err(|_| history_conflict())?;
    Ok((
        StagedHistoryChange::ReplaceTimelineClip {
            track_index,
            index,
            clip: target.clone(),
        },
        ChangeSet::try_single(ProjectChange::TimelineClipUpdated {
            track_id,
            index,
            before: expected.clone(),
            after: target.clone(),
        })?,
    ))
}

pub(super) fn stage_clip_split_history_change(
    project: &ProjectDocument,
    track_id: TrackId,
    index: usize,
    before: &TimelineClipState,
    left_after: &TimelineClipState,
    right_after: &TimelineClipState,
    reverse: bool,
) -> Result<(StagedHistoryChange, ChangeSet), OperationError> {
    let track_index = find_timeline_track_index(project, track_id).ok_or_else(history_conflict)?;
    let track = &project.timeline().tracks()[track_index];
    let mut states = track_states(project, track_index).map_err(|_| history_conflict())?;
    if reverse {
        if states.get(index) != Some(left_after) || states.get(index + 1) != Some(right_after) {
            return Err(history_conflict());
        }
        states.remove(index + 1);
        states[index] = before.clone();
    } else {
        if states.get(index) != Some(before)
            || find_timeline_clip(project, right_after.clip_id).is_some()
            || timeline_clip_count(project).is_none_or(|count| count >= crate::MAX_TIMELINE_CLIPS)
            || states.len() >= crate::MAX_TIMELINE_CLIPS_PER_TRACK
        {
            return Err(history_conflict());
        }
        states[index] = left_after.clone();
        states.try_reserve(1).map_err(|_| history_conflict())?;
        states.insert(index + 1, right_after.clone());
    }
    validate_track_states(project, track.kind(), &states).map_err(|_| history_conflict())?;
    let clips = states_into_domain(states).map_err(|_| history_conflict())?;
    Ok((
        StagedHistoryChange::ReplaceTimelineTrack { track_index, clips },
        ChangeSet::try_single(ProjectChange::TimelineClipSplit {
            track_id,
            index,
            before: before.clone(),
            left_after: left_after.clone(),
            right_after: right_after.clone(),
        })?,
    ))
}

#[allow(clippy::too_many_arguments)]
pub(super) fn stage_clip_ripple_history_change(
    project: &ProjectDocument,
    track_id: TrackId,
    index: usize,
    deleted_clip: &TimelineClipState,
    shifted_count: usize,
    shift_duration: RationalTime,
    reverse: bool,
    guard: Option<RippleHistoryGuard>,
) -> Result<(StagedHistoryChange, ChangeSet), OperationError> {
    let track_index = find_timeline_track_index(project, track_id).ok_or_else(history_conflict)?;
    let track = &project.timeline().tracks()[track_index];
    let mut states = track_states(project, track_index).map_err(|_| history_conflict())?;
    if let Some(guard) = guard {
        let expected_fingerprint = if reverse {
            guard.after_fingerprint
        } else {
            guard.before_fingerprint
        };
        if timeline_states_fingerprint(&states) != expected_fingerprint {
            return Err(history_conflict());
        }
    }
    if reverse {
        let expected_len = index
            .checked_add(shifted_count)
            .ok_or_else(history_conflict)?;
        if states.len() != expected_len
            || timeline_clip_count(project).is_none_or(|count| count >= crate::MAX_TIMELINE_CLIPS)
            || find_timeline_clip(project, deleted_clip.clip_id).is_some()
        {
            return Err(history_conflict());
        }
        states.try_reserve(1).map_err(|_| history_conflict())?;
        states.insert(index, deleted_clip.clone());
        for state in states.iter_mut().skip(index + 1) {
            state.timeline_start = state
                .timeline_start
                .checked_add(shift_duration)
                .map_err(|_| history_conflict())?;
        }
    } else {
        let suffix_len = shifted_count.checked_add(1).ok_or_else(history_conflict)?;
        let expected_len = index.checked_add(suffix_len).ok_or_else(history_conflict)?;
        if states.len() != expected_len || states.get(index) != Some(deleted_clip) {
            return Err(history_conflict());
        }
        states.remove(index);
        for state in states.iter_mut().skip(index) {
            state.timeline_start = state
                .timeline_start
                .checked_sub(shift_duration)
                .map_err(|_| history_conflict())?;
        }
    }
    validate_track_states(project, track.kind(), &states).map_err(|_| history_conflict())?;
    if let Some(guard) = guard {
        let expected_fingerprint = if reverse {
            guard.before_fingerprint
        } else {
            guard.after_fingerprint
        };
        if timeline_states_fingerprint(&states) != expected_fingerprint {
            return Err(history_conflict());
        }
    }
    let clips = states_into_domain(states).map_err(|_| history_conflict())?;
    Ok((
        StagedHistoryChange::ReplaceTimelineTrack { track_index, clips },
        ChangeSet::try_single(ProjectChange::TimelineClipRippleDeleted {
            track_id,
            index,
            deleted_clip: deleted_clip.clone(),
            shifted_count,
            shift_duration,
        })?,
    ))
}

pub(super) fn ensure_clip_insertable_at(
    project: &ProjectDocument,
    track_id: TrackId,
    index: usize,
    clip: &TimelineClipState,
) -> Result<usize, OperationError> {
    let track_index = find_timeline_track_index(project, track_id).ok_or_else(history_conflict)?;
    if find_timeline_clip(project, clip.clip_id).is_some()
        || timeline_clip_count(project).is_none_or(|count| count >= crate::MAX_TIMELINE_CLIPS)
        || project.timeline().tracks()[track_index].clips().len()
            >= crate::MAX_TIMELINE_CLIPS_PER_TRACK
    {
        return Err(history_conflict());
    }
    let actual_index =
        clip_insertion_index(project, track_index, clip, None).map_err(|_| history_conflict())?;
    if actual_index == index {
        Ok(track_index)
    } else {
        Err(history_conflict())
    }
}

pub(super) fn stage_marker_history_change(
    project: &ProjectDocument,
    marker: &TimelineMarkerState,
    index: usize,
    reverse: bool,
    was_added: bool,
) -> Result<(StagedHistoryChange, ChangeSet), OperationError> {
    let remove = reverse == was_added;
    if remove {
        ensure_marker_matches_at(project, index, marker)?;
        Ok((
            StagedHistoryChange::RemoveTimelineMarker { index },
            ChangeSet::try_single(ProjectChange::TimelineMarkerDeleted {
                marker: marker.clone(),
                index,
            })?,
        ))
    } else {
        ensure_marker_insertable_at(project, index, marker)?;
        Ok((
            StagedHistoryChange::InsertTimelineMarker {
                index,
                marker: marker.clone(),
            },
            ChangeSet::try_single(ProjectChange::TimelineMarkerAdded {
                marker: marker.clone(),
                index,
            })?,
        ))
    }
}

pub(super) fn ensure_marker_matches_at(
    project: &ProjectDocument,
    index: usize,
    expected: &TimelineMarkerState,
) -> Result<(), OperationError> {
    if project
        .timeline()
        .markers()
        .get(index)
        .is_some_and(|marker| TimelineMarkerState::from(marker) == *expected)
    {
        Ok(())
    } else {
        Err(history_conflict())
    }
}

pub(super) fn ensure_marker_insertable_at(
    project: &ProjectDocument,
    index: usize,
    marker: &TimelineMarkerState,
) -> Result<(), OperationError> {
    if index > project.timeline().markers().len()
        || project.timeline().markers().len() >= MAX_TIMELINE_MARKERS
        || find_timeline_marker(project, marker.marker_id).is_some()
        || marker_insertion_index(project, marker.marker_id, marker.timeline_time, None) != index
    {
        Err(history_conflict())
    } else {
        Ok(())
    }
}

pub(super) fn stage_marker_move_history_change(
    project: &ProjectDocument,
    marker_id: MarkerId,
    label: &str,
    from: (RationalTime, usize),
    to: (RationalTime, usize),
    reverse: bool,
) -> Result<(StagedHistoryChange, ChangeSet), OperationError> {
    let (current, target) = if reverse { (to, from) } else { (from, to) };
    let Some(marker) = project.timeline().markers().get(current.1) else {
        return Err(history_conflict());
    };
    if marker.id() != marker_id
        || marker.timeline_time() != current.0
        || marker.label() != label
        || marker_insertion_index(project, marker_id, target.0, Some(marker_id)) != target.1
    {
        return Err(history_conflict());
    }
    Ok((
        StagedHistoryChange::MoveTimelineMarker {
            from_index: current.1,
            to_index: target.1,
            to_time: target.0,
        },
        ChangeSet::try_single(ProjectChange::TimelineMarkerMoved {
            marker_id,
            label: label.to_owned(),
            from_time: current.0,
            from_index: current.1,
            to_time: target.0,
            to_index: target.1,
        })?,
    ))
}

pub(super) fn stage_marker_rename_history_change(
    project: &ProjectDocument,
    marker_id: MarkerId,
    time: RationalTime,
    before_label: &str,
    after_label: &str,
    reverse: bool,
) -> Result<(StagedHistoryChange, ChangeSet), OperationError> {
    let (expected, target) = if reverse {
        (after_label, before_label)
    } else {
        (before_label, after_label)
    };
    let Some((index, marker)) = project
        .timeline()
        .markers()
        .iter()
        .enumerate()
        .find(|(_, marker)| marker.id() == marker_id)
    else {
        return Err(history_conflict());
    };
    if marker.timeline_time() != time || marker.label() != expected {
        return Err(history_conflict());
    }
    Ok((
        StagedHistoryChange::RenameTimelineMarker {
            index,
            label: target.to_owned(),
        },
        ChangeSet::try_single(ProjectChange::TimelineMarkerRenamed {
            marker_id,
            time,
            before_label: expected.to_owned(),
            after_label: target.to_owned(),
        })?,
    ))
}

pub(super) fn stage_clip_move_history_change(
    project: &ProjectDocument,
    from: (TrackId, usize),
    to: (TrackId, usize),
    before: &TimelineClipState,
    after: &TimelineClipState,
    reverse: bool,
) -> Result<(StagedHistoryChange, ChangeSet), OperationError> {
    let (
        current_track_id,
        current_index,
        current_state,
        target_track_id,
        target_index,
        target_state,
    ) = if reverse {
        (to.0, to.1, after, from.0, from.1, before)
    } else {
        (from.0, from.1, before, to.0, to.1, after)
    };
    let current_track_index =
        find_timeline_track_index(project, current_track_id).ok_or_else(history_conflict)?;
    let target_track_index =
        find_timeline_track_index(project, target_track_id).ok_or_else(history_conflict)?;
    ensure_clip_matches_at(project, current_track_id, current_index, current_state)?;
    let tracks = project.timeline().tracks();
    if tracks[current_track_index].kind() != tracks[target_track_index].kind() {
        return Err(history_conflict());
    }
    let actual_index = clip_insertion_index(
        project,
        target_track_index,
        target_state,
        Some(target_state.clip_id),
    )
    .map_err(|_| history_conflict())?;
    if actual_index != target_index
        || (current_track_index != target_track_index
            && tracks[target_track_index].clips().len() >= crate::MAX_TIMELINE_CLIPS_PER_TRACK)
    {
        return Err(history_conflict());
    }
    Ok((
        StagedHistoryChange::MoveTimelineClip {
            from_track_index: current_track_index,
            from_index: current_index,
            to_track_index: target_track_index,
            to_index: target_index,
            to_timeline_start: target_state.timeline_start,
        },
        ChangeSet::try_single(ProjectChange::TimelineClipMoved {
            from_track_id: current_track_id,
            from_index: current_index,
            to_track_id: target_track_id,
            to_index: target_index,
            before: current_state.clone(),
            after: target_state.clone(),
        })?,
    ))
}

pub(super) fn find_timeline_track_index(
    project: &ProjectDocument,
    track_id: TrackId,
) -> Option<usize> {
    project
        .timeline()
        .tracks()
        .iter()
        .position(|track| track.id() == track_id)
}

pub(super) fn find_timeline_clip(
    project: &ProjectDocument,
    clip_id: ClipId,
) -> Option<(usize, usize)> {
    project
        .timeline()
        .tracks()
        .iter()
        .enumerate()
        .find_map(|(track_index, track)| {
            track
                .clips()
                .iter()
                .position(|clip| clip.id() == clip_id)
                .map(|clip_index| (track_index, clip_index))
        })
}

pub(super) fn find_timeline_marker(
    project: &ProjectDocument,
    marker_id: MarkerId,
) -> Option<usize> {
    project
        .timeline()
        .markers()
        .iter()
        .position(|marker| marker.id() == marker_id)
}

pub(super) fn marker_insertion_index(
    project: &ProjectDocument,
    marker_id: MarkerId,
    timeline_time: RationalTime,
    excluded_marker_id: Option<MarkerId>,
) -> usize {
    let mut index = 0;
    for marker in project.timeline().markers() {
        if Some(marker.id()) == excluded_marker_id {
            continue;
        }
        if marker.timeline_time() < timeline_time
            || (marker.timeline_time() == timeline_time && marker.id() < marker_id)
        {
            index += 1;
        } else {
            break;
        }
    }
    index
}

/// A marker before the start of the timeline has nowhere to sit.
///
/// Its own code because `INVALID_ARGUMENTS` / "operation arguments are invalid" told a person
/// neither which of the two marker inputs was wrong nor what would be accepted, and a marker is
/// the one timeline object with no second validator to narrow it down.
pub(super) fn validate_marker_time(time: RationalTime) -> Result<(), OperationError> {
    if time.is_negative() {
        Err(OperationError::new(
            OperationErrorCode::TimelineMarkerTimeInvalid,
        ))
    } else {
        Ok(())
    }
}

/// A marker needs words, and a bounded number of them.
pub(super) fn validate_marker_label(label: &str) -> Result<(), OperationError> {
    if label.trim().is_empty() || label.len() > MAX_TIMELINE_MARKER_LABEL_BYTES {
        Err(OperationError::new(
            OperationErrorCode::TimelineMarkerLabelInvalid,
        ))
    } else {
        Ok(())
    }
}

pub(super) fn timeline_clip_count(project: &ProjectDocument) -> Option<usize> {
    project
        .timeline()
        .tracks()
        .iter()
        .try_fold(0usize, |count, track| {
            count.checked_add(track.clips().len())
        })
}

pub(super) fn ensure_timeline_clip_capacity(
    project: &ProjectDocument,
    track_index: usize,
    additional_total: usize,
    additional_track: usize,
    max_total: usize,
    max_per_track: usize,
) -> Result<(), OperationError> {
    let total = timeline_clip_count(project).and_then(|count| count.checked_add(additional_total));
    let track_count = project.timeline().tracks()[track_index]
        .clips()
        .len()
        .checked_add(additional_track);
    if total.is_none_or(|count| count > max_total)
        || track_count.is_none_or(|count| count > max_per_track)
    {
        Err(OperationError::new(
            OperationErrorCode::TimelineLimitExceeded,
        ))
    } else {
        Ok(())
    }
}

pub(super) fn validate_clip_state(
    project: &ProjectDocument,
    track_kind: TrackKind,
    clip: &TimelineClipState,
) -> Result<RationalTime, OperationError> {
    // Two different mistakes, two sentences. `InvalidArguments` names no field, and both of
    // these are numbers a person typed.
    if clip.timeline_start.is_negative() {
        return Err(OperationError::new(
            OperationErrorCode::TimelineClipStartInvalid,
        ));
    }
    if !clip.timeline_duration.is_positive() {
        return Err(OperationError::new(
            OperationErrorCode::TimelineClipDurationInvalid,
        ));
    }
    // A settings block that cannot be valid for its OWN track kind is a bad argument, not a
    // misplaced clip: the two are different mistakes and two lanes assert this one is reported
    // as `InvalidArguments`. What IS the pair is the content kind against the track, and that
    // is the `_` arm below.
    if !clip
        .settings
        .is_valid_for(track_kind, clip.timeline_duration)
    {
        return Err(OperationError::new(OperationErrorCode::InvalidArguments));
    }
    match (&clip.content, track_kind) {
        (
            ClipContent::Media {
                media_id,
                source_range,
                playback_rate,
                reversed: _,
                frozen: _,
            },
            TrackKind::Video | TrackKind::Audio,
        ) => {
            if source_range.start().is_negative()
                || !source_range.duration().is_positive()
                || playback_rate.numerator() > 16 * playback_rate.denominator()
                || playback_rate.denominator() > 16 * playback_rate.numerator()
                || playback_rate.apply(clip.timeline_duration).ok() != Some(source_range.duration())
            {
                return Err(OperationError::new(OperationErrorCode::InvalidArguments));
            }
            let source_end = source_range
                .start()
                .checked_add(source_range.duration())
                .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
            let media = project
                .media_items()
                .iter()
                .find(|item| item.id() == *media_id)
                .ok_or_else(|| OperationError::new(OperationErrorCode::MediaNotFound))?;
            let (compatible, stream_duration) = crate::timeline::matching_stream(track_kind, media);
            if !compatible {
                return Err(OperationError::new(
                    OperationErrorCode::TimelineMediaIncompatible,
                ));
            }
            if stream_duration
                .or(media.metadata().duration())
                .is_some_and(|duration| source_end > duration)
            {
                // The ONE case here where the caller is asking for media that does not exist:
                // `source_end` is past the end of what was recorded, so the clip would hold a
                // freeze nobody asked for. Every other refusal in this block is a malformed
                // argument.
                return Err(OperationError::new(
                    OperationErrorCode::TimelineSourceRangeOutsideMedia,
                ));
            }
        }
        (ClipContent::Text { text, formatting }, TrackKind::Text)
        | (ClipContent::Caption { text, formatting }, TrackKind::Caption) => {
            let max_bytes = if track_kind == TrackKind::Caption {
                crate::MAX_TIMELINE_CAPTION_BYTES
            } else {
                crate::MAX_TIMELINE_TEXT_BYTES
            };
            if text.trim().is_empty() || text.len() > max_bytes || !formatting.is_valid() {
                return Err(OperationError::new(OperationErrorCode::InvalidArguments));
            }
        }
        // A compound clip draws a sequence, so the sequence has to exist and the
        // clip has to be able to reach it without going deeper than the ceiling.
        // This is the same walk the codec runs on read; it runs here too because a
        // command is a second door into the same state and a rule enforced at one
        // door is a rule a caller can walk around.
        (ClipContent::Compound { sequence_id }, TrackKind::Video) => {
            let sequence = project
                .sequence(*sequence_id)
                .ok_or_else(|| OperationError::new(OperationErrorCode::TimelineSequenceNotFound))?;
            let mut by_id = std::collections::HashMap::with_capacity(project.sequences().len());
            for held in project.sequences() {
                if held.id() != *sequence_id {
                    by_id.insert(held.id(), held.timeline());
                }
            }
            by_id.insert(sequence.id(), sequence.timeline());
            sequence
                .timeline()
                .validate_compound_references(&by_id, 1, &mut vec![sequence.id()])
                .map_err(|_| OperationError::new(OperationErrorCode::TimelineSequenceTooDeep))?;
        }
        // The clip is legal and the TRACK is the wrong place for it. Saying so is not
        // pedantry: a title dropped on a video track and a malformed envelope need
        // different next steps, and "operation arguments are invalid" names neither.
        _ => {
            return Err(OperationError::new(
                OperationErrorCode::TimelineClipKindIncompatible,
            ));
        }
    }
    clip.timeline_start
        .checked_add(clip.timeline_duration)
        .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))
}

pub(super) fn clip_insertion_index(
    project: &ProjectDocument,
    track_index: usize,
    clip: &TimelineClipState,
    excluded_clip_id: Option<ClipId>,
) -> Result<usize, OperationError> {
    let track = &project.timeline().tracks()[track_index];
    let clip_end = validate_clip_state(project, track.kind(), clip)?;
    let mut insertion_index = 0;
    for existing in track.clips() {
        if Some(existing.id()) == excluded_clip_id {
            continue;
        }
        let existing_end = existing
            .timeline_start()
            .checked_add(existing.timeline_duration())
            .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
        if clip.timeline_start < existing_end && existing.timeline_start() < clip_end {
            return Err(OperationError::new(OperationErrorCode::TimelineOverlap));
        }
        if existing.timeline_start() < clip.timeline_start {
            insertion_index += 1;
        } else {
            return Ok(insertion_index);
        }
    }
    Ok(insertion_index)
}

/// Moves which part of the media a clip shows, without moving it on the timeline.
///
/// A slip is a trim-shaped operation with a different meaning: the timeline span
/// stays and the SOURCE window slides. It therefore cannot share the trim-head
/// rule, because trimming a reversed clip's head legitimately leaves the source
/// start alone while slipping must still move the window. The delta is timeline
/// time, so it converts through the clip's rate, and the direction is preserved.
pub(super) fn slip_content(
    content: &ClipContent,
    delta: RationalTime,
) -> Result<ClipContent, OperationError> {
    match content {
        ClipContent::Media {
            media_id,
            source_range,
            playback_rate,
            reversed,
            frozen,
        } => {
            let invalid = || OperationError::new(OperationErrorCode::InvalidArguments);
            if *frozen {
                // A frozen clip holds one source time; it has no window to slide.
                return Ok(content.clone());
            }
            let source_delta = playback_rate.apply(delta).map_err(|_| invalid())?;
            let source_start = source_range
                .start()
                .checked_add(source_delta)
                .map_err(|_| invalid())?;
            let source_range =
                TimeRange::new(source_start, source_range.duration()).map_err(|_| invalid())?;
            Ok(ClipContent::Media {
                media_id: *media_id,
                source_range,
                playback_rate: *playback_rate,
                reversed: *reversed,
                frozen: *frozen,
            })
        }
        _ => Ok(content.clone()),
    }
}

/// Trims a media clip's head to a new TIMELINE duration.
///
/// `delta` and `duration` are timeline time; `source_range` is source time, and the
/// two are the identity only at 1x forward. The source start moves by the delta
/// converted through the clip's rate, and the source duration becomes the new
/// timeline duration converted the same way. A reversed clip walks its source
/// backwards, so trimming the head drops the source's TAIL and the start does not
/// move. `frozen` and `reversed` are carried through: a trim is not an instruction
/// to change direction, and the previous form reset both to false, silently
/// un-reversing every trimmed clip.
pub(super) fn trim_content_start(
    content: &ClipContent,
    delta: RationalTime,
    duration: RationalTime,
) -> Result<ClipContent, OperationError> {
    match content {
        ClipContent::Media {
            media_id,
            source_range,
            playback_rate,
            reversed,
            frozen,
        } => {
            let invalid = || OperationError::new(OperationErrorCode::InvalidArguments);
            let source_duration = playback_rate.apply(duration).map_err(|_| invalid())?;
            let source_start = if *frozen {
                // A frozen clip shows one frame; trimming changes how long it holds.
                source_range.start()
            } else if *reversed {
                // The head of a reversed clip is the end of the source.
                source_range.start()
            } else {
                let source_delta = playback_rate.apply(delta).map_err(|_| invalid())?;
                source_range
                    .start()
                    .checked_add(source_delta)
                    .map_err(|_| invalid())?
            };
            let source_range =
                TimeRange::new(source_start, source_duration).map_err(|_| invalid())?;
            Ok(ClipContent::Media {
                media_id: *media_id,
                source_range,
                playback_rate: *playback_rate,
                reversed: *reversed,
                frozen: *frozen,
            })
        }
        _ => Ok(content.clone()),
    }
}

/// Trims a media clip's tail to a new TIMELINE duration.
///
/// Only the duration changes, and it changes in source units. The start and the
/// direction stay as they were.
pub(super) fn trim_content_end(
    content: &ClipContent,
    duration: RationalTime,
) -> Result<ClipContent, OperationError> {
    match content {
        ClipContent::Media {
            media_id,
            source_range,
            playback_rate,
            reversed,
            frozen,
        } => {
            let invalid = || OperationError::new(OperationErrorCode::InvalidArguments);
            let source_duration = playback_rate.apply(duration).map_err(|_| invalid())?;
            let source_range =
                TimeRange::new(source_range.start(), source_duration).map_err(|_| invalid())?;
            Ok(ClipContent::Media {
                media_id: *media_id,
                source_range,
                playback_rate: *playback_rate,
                reversed: *reversed,
                frozen: *frozen,
            })
        }
        _ => Ok(content.clone()),
    }
}

/// Splits one clip's content into the halves a timeline split produces.
///
/// A timeline split is expressed in TIMELINE time, but a media clip's
/// `source_range` is expressed in SOURCE time, and the two are only the identity
/// at 1x playing forward. At 2x one second of timeline consumes two seconds of
/// source, so the right half must begin two seconds further into the source, not
/// one; and a reversed clip walks its source backwards, so the half that plays
/// LATER shows the EARLIER source, which means the left half owns the tail and the
/// right half owns the head.
///
/// The previous form added the timeline durations straight to the source range.
/// That was right only at 1x forward, and it failed visibly: a 2x clip could not be
/// split at all, because the halves' source durations no longer added up to the
/// original range and the clip invariant rejected the result. A reversed clip
/// split silently handed both halves the same footage in the same order.
///
/// `frozen` keeps its meaning: a frozen clip holds one source time, so neither half
/// advances the source and both keep the original range.
pub(super) fn split_content(
    content: &ClipContent,
    left_duration: RationalTime,
    right_duration: RationalTime,
) -> Result<(ClipContent, ClipContent), OperationError> {
    match content {
        ClipContent::Media {
            media_id,
            source_range,
            playback_rate,
            reversed,
            frozen,
        } => {
            let invalid = || OperationError::new(OperationErrorCode::InvalidArguments);
            // A frozen clip shows one frame for its whole length; there is no
            // source span to divide, so both halves keep the source it holds.
            let (left_parts, right_parts) = if *frozen {
                (
                    (source_range.start(), source_range.duration()),
                    (source_range.start(), source_range.duration()),
                )
            } else {
                let left_source = playback_rate.apply(left_duration).map_err(|_| invalid())?;
                let right_source = playback_rate.apply(right_duration).map_err(|_| invalid())?;
                if *reversed {
                    // Walking backwards, the left half covers the END of the range.
                    let left_start = source_range
                        .start()
                        .checked_add(source_range.duration())
                        .and_then(|end| end.checked_sub(left_source))
                        .map_err(|_| invalid())?;
                    let right_start = source_range.start();
                    ((left_start, left_source), (right_start, right_source))
                } else {
                    let right_start = source_range
                        .start()
                        .checked_add(left_source)
                        .map_err(|_| invalid())?;
                    (
                        (source_range.start(), left_source),
                        (right_start, right_source),
                    )
                }
            };
            Ok((
                ClipContent::Media {
                    media_id: *media_id,
                    source_range: TimeRange::new(left_parts.0, left_parts.1)
                        .map_err(|_| invalid())?,
                    playback_rate: *playback_rate,
                    reversed: *reversed,
                    frozen: *frozen,
                },
                ClipContent::Media {
                    media_id: *media_id,
                    source_range: TimeRange::new(right_parts.0, right_parts.1)
                        .map_err(|_| invalid())?,
                    playback_rate: *playback_rate,
                    reversed: *reversed,
                    frozen: *frozen,
                },
            ))
        }
        _ => Ok((content.clone(), content.clone())),
    }
}

pub(super) fn ensure_media_id_available(
    project: &ProjectDocument,
    id: MediaId,
) -> Result<(), OperationError> {
    if project.media_items().iter().any(|item| item.id() == id) {
        Err(OperationError::new(
            OperationErrorCode::MediaIdAlreadyExists,
        ))
    } else {
        Ok(())
    }
}

pub(super) fn ensure_media_source_available(
    project: &ProjectDocument,
    source: &crate::MediaSourceRef,
) -> Result<(), OperationError> {
    if project
        .media_items()
        .iter()
        .any(|item| item.source() == source)
    {
        Err(OperationError::new(
            OperationErrorCode::MediaSourceAlreadyExists,
        ))
    } else {
        Ok(())
    }
}

pub(super) fn ensure_media_matches_at(
    project: &ProjectDocument,
    index: usize,
    item: &MediaItem,
) -> Result<(), OperationError> {
    if project.media_items().get(index) == Some(item) {
        Ok(())
    } else {
        Err(OperationError::new(OperationErrorCode::HistoryConflict))
    }
}

pub(super) fn ensure_media_insertable(
    project: &ProjectDocument,
    index: usize,
    item: &MediaItem,
) -> Result<(), OperationError> {
    if index > project.media_items().len()
        || project
            .media_items()
            .iter()
            .any(|current| current.id() == item.id() || current.source() == item.source())
    {
        Err(OperationError::new(OperationErrorCode::HistoryConflict))
    } else {
        Ok(())
    }
}
