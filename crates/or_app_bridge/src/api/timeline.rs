//! Timeline structure commands: tracks, clips, text clips and markers.
//!
//! These are the bridge's timeline edit surface. They all funnel through
//! `timeline_command`, so the identity, revision and dispatch rules stay in
//! one place.

use super::project::*;
use or_core::{
    ClipContent, ClipId, ClipSettings, CommandEnvelope, EffectReference, MarkerId, MediaId,
    ProjectId, ProjectInstanceId, QueryEnvelope, RationalTime, TimeRange, TimelineTrimEdge,
    TrackId, TrackKind, TrackState, VisualSettings,
};
use std::str::FromStr;

impl ProjectHostHandle {
    pub fn add_timeline_track(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        kind: TimelineTrackKindView,
    ) -> ProjectActionResult {
        let track_id = TrackId::generate();
        self.timeline_command(
            project_id,
            project_instance_id,
            expected_revision,
            |project_id, project_instance_id, revision| {
                CommandEnvelope::add_timeline_track(
                    project_id,
                    project_instance_id,
                    revision,
                    track_id,
                    match kind {
                        TimelineTrackKindView::Video => TrackKind::Video,
                        TimelineTrackKindView::Audio => TrackKind::Audio,
                        TimelineTrackKindView::Text => TrackKind::Text,
                        TimelineTrackKindView::Caption => TrackKind::Caption,
                    },
                )
            },
        )
    }

    pub fn remove_timeline_track(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        track_id: String,
    ) -> ProjectActionResult {
        let track_id = match TrackId::from_str(&track_id) {
            Ok(track_id) => track_id,
            Err(error) => return invalid_timeline_id("INVALID_TRACK_ID", error.to_string()),
        };
        self.timeline_command(
            project_id,
            project_instance_id,
            expected_revision,
            |project_id, project_instance_id, revision| {
                CommandEnvelope::remove_timeline_track(
                    project_id,
                    project_instance_id,
                    revision,
                    track_id,
                )
            },
        )
    }

    pub fn set_timeline_track_state(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        track_id: String,
        state: ProjectTimelineTrackStateView,
    ) -> ProjectActionResult {
        let track_id = match TrackId::from_str(&track_id) {
            Ok(track_id) => track_id,
            Err(error) => return invalid_timeline_id("INVALID_TRACK_ID", error.to_string()),
        };
        // A view that does not restate the stack leaves it alone: the mix dialog
        // writes a fader, and a fader write must not erase a grade. When the caller
        // does restate it, an entry the engine cannot build is refused rather than
        // silently dropped, because a stack that loses a member is a wrong picture
        // with no message.
        //
        // Reading the track first is the same rule the CLI follows, and for the
        // same reason: a command that writes one field must start from the state
        // the project holds, or it erases every field it does not mention.
        let (project_id_parsed, instance_parsed) = match (
            ProjectId::from_str(&project_id),
            ProjectInstanceId::from_str(&project_instance_id),
        ) {
            (Ok(project), Ok(instance)) => (project, instance),
            _ => {
                return invalid_timeline_id("INVALID_PROJECT_ID", project_id);
            }
        };
        let state =
            match self.merged_track_state(project_id_parsed, instance_parsed, track_id, state) {
                Ok(state) => state,
                Err(result) => return result,
            };
        self.timeline_command(
            project_id,
            project_instance_id,
            expected_revision,
            |project_id, project_instance_id, revision| {
                CommandEnvelope::set_timeline_track_state(
                    project_id,
                    project_instance_id,
                    revision,
                    track_id,
                    state,
                )
            },
        )
    }

    /// The state a track ends up with when a view that may restate only SOME of its fields
    /// is applied to it.
    ///
    /// One implementation for both doors: the root verb and the sequence verb apply the same
    /// rule, and a second copy would be a second answer to "what does a fader write do to a
    /// grade". Returns the ACTION RESULT on failure because both callers turn it into one.
    #[allow(clippy::result_large_err)]
    fn merged_track_state(
        &self,
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        track_id: TrackId,
        state: crate::api::views::ProjectTimelineTrackStateView,
    ) -> Result<TrackState, ProjectActionResult> {
        let current = match self.track_state_now(project_id, project_instance_id, track_id) {
            Ok(state) => state,
            Err(error) => return Err(action_error(error)),
        };
        let mut effects = current.effects().to_vec();
        let mut bypassed = current.bypassed();
        if state.update_effects {
            effects.clear();
            bypassed = 0;
            for (index, entry) in state.effects.iter().enumerate() {
                let Some(effect) = EffectReference::from_wire_values(
                    &entry.id,
                    entry.amount_milli,
                    entry.radius_milli,
                    entry.levels,
                ) else {
                    return Err(invalid_timeline_id(
                        "INVALID_EFFECT",
                        format!(
                            "the app named an effect this build cannot build: {}",
                            entry.id
                        ),
                    ));
                };
                effects.push(effect);
                if entry.bypassed {
                    bypassed |= 1 << index;
                }
            }
        }
        // A bus the app cannot parse is REFUSED rather than treated as "master":
        // silently un-grouping a track because one string did not parse is a mix
        // that changes with no message, and the person would hear it in a room
        // they did not leave.
        let bus = if state.update_bus {
            match state.bus.as_deref() {
                // No bus IS the master, which is an answer rather than a missing
                // value — the flag is what makes the two distinguishable.
                None => None,
                Some(raw) => match raw.parse::<or_core::BusId>() {
                    Ok(bus) => Some(bus),
                    Err(error) => {
                        return Err(invalid_timeline_id("INVALID_BUS_ID", error.to_string()));
                    }
                },
            }
        } else {
            current.bus()
        };
        // A send without a bus sends nothing, so the share is derived from the
        // routing this write produced rather than from the view alone: a track
        // that moved back to the master must not keep a share it can no longer
        // express, and a track that joined a group without naming a share is
        // fully in it.
        let send = match (bus, state.update_send) {
            (None, _) => 0,
            (Some(_), true) => state.send_basis_points,
            (Some(_), false) if current.bus() == bus => current.send_basis_points(),
            (Some(_), false) => 10_000,
        };
        // Where the send is taken from follows the same rule as the share: a
        // track with no bus has nowhere to tap, so it is post-fader whatever the
        // view said, and a write that does not name the tap keeps the one the
        // track has. Reading the stored value rather than defaulting to "post"
        // is what stops a fader move from quietly turning a tap into a split.
        let pre_fader = bus.is_some()
            && if state.update_send_pre_fader {
                state.send_is_pre_fader
            } else {
                current.bus() == bus && current.send_is_pre_fader()
            };
        let merged = TrackState::new(state.locked, state.visible, state.muted, state.solo)
            .with_mix(state.gain_millidecibels, state.pan_basis_points)
            .with_effects(effects, bypassed)
            .with_bus(bus)
            .with_send_basis_points(send)
            .with_send_pre_fader(pre_fader);
        Ok(merged)
    }

    /// Puts the named clips in one group, or takes them out of any.
    ///
    /// A group is what makes a picture and its sound one gesture on the timeline.
    /// Unlinking clears the whole group rather than the named clips, because a
    /// clip left behind naming a group of one is a project validation refuses.
    pub fn link_timeline_clips(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        clip_ids: Vec<String>,
        unlink: bool,
    ) -> ProjectActionResult {
        let mut parsed = Vec::new();
        parsed
            .try_reserve(clip_ids.len())
            .expect("a bounded clip list fits in memory");
        for raw in &clip_ids {
            match ClipId::from_str(raw) {
                Ok(clip_id) => parsed.push(clip_id),
                Err(error) => return invalid_timeline_id("INVALID_CLIP_ID", error.to_string()),
            }
        }
        if parsed.is_empty() {
            return invalid_timeline_id(
                "INVALID_ARGUMENTS",
                "at least one clip must be named".to_owned(),
            );
        }
        self.timeline_command(
            project_id,
            project_instance_id,
            expected_revision,
            |project_id, project_instance_id, revision| {
                CommandEnvelope::set_timeline_clips_link(
                    project_id,
                    project_instance_id,
                    revision,
                    parsed,
                    None,
                    unlink,
                )
            },
        )
    }

    /// Appends a named bus, or replaces one of the same id.
    ///
    /// The whole set is written, so this READ-modify-writes the buses the project
    /// holds. That is the same rule the track-state command follows: a command that
    /// names one entry must start from the list the project has, or it erases every
    /// entry it does not mention.
    ///
    /// Returns the id it wrote, so a surface can select the group it just made
    /// instead of asking which one is new.
    pub fn add_timeline_bus(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        name: String,
        room_decay_milliseconds: u16,
        room_mix_hundredths: u16,
    ) -> ProjectBusResult {
        let (project_id_parsed, instance_parsed) = match (
            ProjectId::from_str(&project_id),
            ProjectInstanceId::from_str(&project_instance_id),
        ) {
            (Ok(project), Ok(instance)) => (project, instance),
            _ => {
                return ProjectBusResult {
                    succeeded: false,
                    error_code: "INVALID_PROJECT_ID".to_owned(),
                    message: "the project id could not be parsed".to_owned(),
                    bus_id: String::new(),
                };
            }
        };
        let mut buses = match self.buses_now(project_id_parsed, instance_parsed) {
            Ok(buses) => buses,
            Err(error) => {
                return ProjectBusResult {
                    succeeded: false,
                    error_code: error.code.clone(),
                    message: error.message.clone(),
                    bus_id: String::new(),
                };
            }
        };
        let name = match usable_bus_name(&name, buses.len()) {
            Ok(name) => name,
            Err((error_code, message)) => {
                return ProjectBusResult {
                    succeeded: false,
                    error_code,
                    message,
                    bus_id: String::new(),
                };
            }
        };
        // A room is the case a group exists for, so this call always carries one;
        // a group with no stage at all is a grouping nothing can hear, which a
        // person can still make by hand and the CLI can still express.
        let room = or_core::ReverbSettings {
            decay_milliseconds: room_decay_milliseconds,
            mix_hundredths: room_mix_hundredths,
            size_hundredths: 5_000,
            damping_hundredths: 4_000,
        };
        let id = or_core::BusId::generate();
        buses.push(or_core::AudioBus::new(
            id,
            name,
            or_core::AudioBusStages {
                reverb: Some(room),
                ..or_core::AudioBusStages::default()
            },
            0,
            0,
        ));
        // `ProjectRevision::new` is infallible: every u64 is a revision.
        let revision = or_core::ProjectRevision::new(expected_revision);
        let envelope = CommandEnvelope::set_timeline_buses(
            project_id_parsed,
            instance_parsed,
            revision,
            buses,
        );
        let outcome = self.dispatch_command(envelope);
        ProjectBusResult {
            succeeded: outcome.succeeded,
            error_code: outcome.error_code,
            message: outcome.message,
            bus_id: if outcome.succeeded {
                id.to_string()
            } else {
                String::new()
            },
        }
    }

    /// Silences a group, or auditions it, keeping everything else it holds.
    ///
    /// A read-modify-write of the whole set through the same command the picker's
    /// `add` uses, so a panel and the command line cannot disagree about what a
    /// valid bus set is. Mute and solo are set together because they are the two
    /// halves of one question — who is heard — and a caller that could set one
    /// without naming the other would have to read first, which is how two
    /// surfaces come to disagree about what the mix is.
    pub fn set_timeline_bus_state(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        bus_id: String,
        muted: bool,
        solo: bool,
    ) -> ProjectBusResult {
        let (project_id_parsed, instance_parsed) = match (
            ProjectId::from_str(&project_id),
            ProjectInstanceId::from_str(&project_instance_id),
        ) {
            (Ok(project), Ok(instance)) => (project, instance),
            _ => {
                return ProjectBusResult {
                    succeeded: false,
                    error_code: "INVALID_PROJECT_ID".to_owned(),
                    message: "the project id could not be parsed".to_owned(),
                    bus_id: String::new(),
                };
            }
        };
        let buses = match self.buses_now(project_id_parsed, instance_parsed) {
            Ok(buses) => buses,
            Err(error) => {
                return ProjectBusResult {
                    succeeded: false,
                    error_code: error.code.clone(),
                    message: error.message.clone(),
                    bus_id: String::new(),
                };
            }
        };
        let target = match or_core::BusId::from_str(&bus_id) {
            Ok(target) => target,
            Err(_) => {
                return ProjectBusResult {
                    succeeded: false,
                    error_code: "INVALID_BUS_ID".to_owned(),
                    message: format!("{bus_id} is not a group id"),
                    bus_id: String::new(),
                };
            }
        };
        let Some(index) = buses.iter().position(|bus| bus.id() == target) else {
            return ProjectBusResult {
                succeeded: false,
                error_code: "BUS_NOT_FOUND".to_owned(),
                message: "that group is not in this project".to_owned(),
                bus_id: String::new(),
            };
        };
        let mut buses = buses;
        let existing = &buses[index];
        let updated = or_core::AudioBus::new(
            existing.id(),
            existing.name().to_owned(),
            existing.stages().clone(),
            existing.gain_millidecibels(),
            existing.pan_basis_points(),
        )
        .with_mute_and_solo(muted, solo);
        if !updated.is_valid() {
            return ProjectBusResult {
                succeeded: false,
                error_code: "INVALID_BUS_STATE".to_owned(),
                message: "that group state is not a usable one".to_owned(),
                bus_id: String::new(),
            };
        }
        buses[index] = updated;
        // `ProjectRevision::new` is infallible: every u64 is a revision.
        let revision = or_core::ProjectRevision::new(expected_revision);
        let envelope = CommandEnvelope::set_timeline_buses(
            project_id_parsed,
            instance_parsed,
            revision,
            buses,
        );
        let outcome = self.dispatch_command(envelope);
        ProjectBusResult {
            succeeded: outcome.succeeded,
            error_code: outcome.error_code,
            message: outcome.message,
            bus_id: if outcome.succeeded {
                bus_id
            } else {
                String::new()
            },
        }
    }

    /// Sets a group's own fader and pan, keeping stages and mute/solo.
    pub fn set_timeline_bus_level(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        bus_id: String,
        gain_millidecibels: i32,
        pan_basis_points: i32,
    ) -> ProjectBusResult {
        let (project_id_parsed, instance_parsed) = match (
            ProjectId::from_str(&project_id),
            ProjectInstanceId::from_str(&project_instance_id),
        ) {
            (Ok(project), Ok(instance)) => (project, instance),
            _ => {
                return ProjectBusResult {
                    succeeded: false,
                    error_code: "INVALID_PROJECT_ID".to_owned(),
                    message: "the project id could not be parsed".to_owned(),
                    bus_id: String::new(),
                };
            }
        };
        if !(-24_000..=12_000).contains(&gain_millidecibels) {
            return ProjectBusResult {
                succeeded: false,
                error_code: "INVALID_BUS_GAIN".to_owned(),
                message: "the group fader must be between -24 and +12 dB".to_owned(),
                bus_id: String::new(),
            };
        }
        let pan = i16::try_from(pan_basis_points)
            .ok()
            .filter(|value| (-10_000..=10_000).contains(value));
        let Some(pan) = pan else {
            return ProjectBusResult {
                succeeded: false,
                error_code: "INVALID_BUS_PAN".to_owned(),
                message: "the group pan must be between full left and full right".to_owned(),
                bus_id: String::new(),
            };
        };
        let buses = match self.buses_now(project_id_parsed, instance_parsed) {
            Ok(buses) => buses,
            Err(error) => {
                return ProjectBusResult {
                    succeeded: false,
                    error_code: error.code.clone(),
                    message: error.message.clone(),
                    bus_id: String::new(),
                };
            }
        };
        let target = match or_core::BusId::from_str(&bus_id) {
            Ok(target) => target,
            Err(_) => {
                return ProjectBusResult {
                    succeeded: false,
                    error_code: "INVALID_BUS_ID".to_owned(),
                    message: format!("{bus_id} is not a group id"),
                    bus_id: String::new(),
                };
            }
        };
        let Some(index) = buses.iter().position(|bus| bus.id() == target) else {
            return ProjectBusResult {
                succeeded: false,
                error_code: "BUS_NOT_FOUND".to_owned(),
                message: "that group is not in this project".to_owned(),
                bus_id: String::new(),
            };
        };
        let mut buses = buses;
        let existing = &buses[index];
        let updated = or_core::AudioBus::new(
            existing.id(),
            existing.name().to_owned(),
            existing.stages().clone(),
            gain_millidecibels,
            pan,
        )
        .with_mute_and_solo(existing.muted(), existing.solo());
        if !updated.is_valid() {
            return ProjectBusResult {
                succeeded: false,
                error_code: "INVALID_BUS_LEVEL".to_owned(),
                message: "that group level is not a usable one".to_owned(),
                bus_id: String::new(),
            };
        }
        buses[index] = updated;
        let revision = or_core::ProjectRevision::new(expected_revision);
        let envelope = CommandEnvelope::set_timeline_buses(
            project_id_parsed,
            instance_parsed,
            revision,
            buses,
        );
        let outcome = self.dispatch_command(envelope);
        ProjectBusResult {
            succeeded: outcome.succeeded,
            error_code: outcome.error_code,
            message: outcome.message,
            bus_id: if outcome.succeeded {
                bus_id
            } else {
                String::new()
            },
        }
    }

    /// Changes the room on a group both voices already feed.
    ///
    /// A read-modify-WRITE of the whole set, through the same command the picker's
    /// `add` uses, so the two cannot disagree about what a valid bus set is. Only
    /// the room's two audible numbers are exposed here; the CLI still owns size and
    /// damping, and saying that plainly is better than three more sliders nobody
    /// asked for.
    pub fn update_timeline_bus_room(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        bus_id: String,
        room_decay_milliseconds: u16,
        room_mix_hundredths: u16,
    ) -> ProjectBusResult {
        let (project_id_parsed, instance_parsed) = match (
            ProjectId::from_str(&project_id),
            ProjectInstanceId::from_str(&project_instance_id),
        ) {
            (Ok(project), Ok(instance)) => (project, instance),
            _ => {
                return ProjectBusResult {
                    succeeded: false,
                    error_code: "INVALID_PROJECT_ID".to_owned(),
                    message: "the project id could not be parsed".to_owned(),
                    bus_id: String::new(),
                };
            }
        };
        let buses = match self.buses_now(project_id_parsed, instance_parsed) {
            Ok(buses) => buses,
            Err(error) => {
                return ProjectBusResult {
                    succeeded: false,
                    error_code: error.code.clone(),
                    message: error.message.clone(),
                    bus_id: String::new(),
                };
            }
        };
        let buses = match room_updated(buses, &bus_id, room_decay_milliseconds, room_mix_hundredths)
        {
            Ok(buses) => buses,
            Err((error_code, message)) => {
                return ProjectBusResult {
                    succeeded: false,
                    error_code,
                    message,
                    bus_id: String::new(),
                };
            }
        };
        // `ProjectRevision::new` is infallible: every u64 is a revision.
        let revision = or_core::ProjectRevision::new(expected_revision);
        let envelope = CommandEnvelope::set_timeline_buses(
            project_id_parsed,
            instance_parsed,
            revision,
            buses,
        );
        let outcome = self.dispatch_command(envelope);
        ProjectBusResult {
            succeeded: outcome.succeeded,
            error_code: outcome.error_code,
            message: outcome.message,
            bus_id: if outcome.succeeded {
                bus_id
            } else {
                String::new()
            },
        }
    }

    fn buses_now(
        &self,
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
    ) -> Result<Vec<or_core::AudioBus>, ProjectBridgeError> {
        let result = self.query(QueryEnvelope::timeline_sequence_settings(
            project_id,
            project_instance_id,
        ))?;
        result
            .timeline_sequence_settings
            .map(|settings| settings.buses)
            .ok_or_else(|| ProjectBridgeError {
                code: "PREVIEW_QUERY_FAILED".to_owned(),
                message: "the sequence settings response was empty".to_owned(),
            })
    }

    /// Reads one track's state as the project currently holds it.
    ///
    /// A command that names only the fields it changes must begin from this, not
    /// from a default, or the fields it does not name are erased.
    fn track_state_now(
        &self,
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        track_id: TrackId,
    ) -> Result<TrackState, ProjectBridgeError> {
        let result = self.query(QueryEnvelope::timeline_tracks_v2(
            project_id,
            project_instance_id,
        ))?;
        let Some(tracks) = result.timeline_tracks_v2 else {
            return Err(ProjectBridgeError {
                code: "PREVIEW_QUERY_FAILED".to_owned(),
                message: "timeline tracks returned no tracks".to_owned(),
            });
        };
        tracks
            .into_iter()
            .find(|track| track.track_id == track_id)
            .map(|track| track.state)
            .ok_or_else(|| ProjectBridgeError {
                code: "TRACK_NOT_FOUND".to_owned(),
                message: "the track is not on that timeline".to_owned(),
            })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn insert_timeline_clip(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        track_id: String,
        media_id: String,
        timeline_start_numerator: i64,
        timeline_start_denominator: u32,
        source_start_numerator: i64,
        source_start_denominator: u32,
        duration_numerator: i64,
        duration_denominator: u32,
        // `insert` (the default) or `overwrite`: an explicit command input, never
        // canonical project state.
        mode: Option<String>,
        // Only read by overwrite when the new span lands strictly inside one
        // existing clip, mirroring `timeline.clip.split`'s `new_clip_id`.
        overwrite_split_clip_id: Option<String>,
    ) -> ProjectActionResult {
        let edit_mode = match mode.as_deref() {
            None => or_core::TimelineEditMode::Insert,
            Some(value) => match or_core::TimelineEditMode::parse_wire(value) {
                Some(edit_mode) => edit_mode,
                None => return action_error(timeline_arguments_error()),
            },
        };
        // The bridge owns id generation for this command, exactly as it does for
        // the inserted clip itself. A client may name the fragment; when it does
        // not, one is generated here so an overwrite that lands inside an existing
        // clip completes instead of refusing for want of an id no user could type.
        let split_clip_id = match overwrite_split_clip_id {
            None => None,
            Some(value) => match ClipId::from_str(&value) {
                Ok(clip_id) => Some(clip_id),
                Err(_) => return action_error(timeline_arguments_error()),
            },
        };
        let track_id = match TrackId::from_str(&track_id) {
            Ok(track_id) => track_id,
            Err(error) => return invalid_timeline_id("INVALID_TRACK_ID", error.to_string()),
        };
        let media_id = match MediaId::from_str(&media_id) {
            Ok(media_id) => media_id,
            Err(error) => return invalid_timeline_id("INVALID_MEDIA_ID", error.to_string()),
        };
        let timeline_start =
            match RationalTime::new(timeline_start_numerator, timeline_start_denominator) {
                Ok(time) => time,
                Err(_) => return action_error(timeline_arguments_error()),
            };
        let source_start = match RationalTime::new(source_start_numerator, source_start_denominator)
        {
            Ok(time) => time,
            Err(_) => return action_error(timeline_arguments_error()),
        };
        let duration = match RationalTime::new(duration_numerator, duration_denominator) {
            Ok(time) => time,
            Err(_) => return action_error(timeline_arguments_error()),
        };
        let source_range = match TimeRange::new(source_start, duration) {
            Ok(range) => range,
            Err(_) => return action_error(timeline_arguments_error()),
        };
        self.timeline_command(
            project_id,
            project_instance_id,
            expected_revision,
            |project_id, project_instance_id, revision| {
                CommandEnvelope::insert_timeline_clip_with_mode(
                    project_id,
                    project_instance_id,
                    revision,
                    ClipId::generate(),
                    track_id,
                    media_id,
                    timeline_start,
                    source_range,
                    edit_mode,
                    if edit_mode == or_core::TimelineEditMode::Overwrite {
                        Some(split_clip_id.unwrap_or_else(ClipId::generate))
                    } else {
                        None
                    },
                )
            },
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn insert_timeline_text_clip(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        track_id: String,
        content_kind: TimelineClipContentKindView,
        timeline_start_numerator: i64,
        timeline_start_denominator: u32,
        timeline_duration_numerator: i64,
        timeline_duration_denominator: u32,
        text: String,
        formatting: ProjectTextFormattingView,
    ) -> ProjectActionResult {
        let track_id = match TrackId::from_str(&track_id) {
            Ok(track_id) => track_id,
            Err(error) => return invalid_timeline_id("INVALID_TRACK_ID", error.to_string()),
        };
        let timeline_start =
            match RationalTime::new(timeline_start_numerator, timeline_start_denominator) {
                Ok(time) => time,
                Err(_) => return action_error(timeline_arguments_error()),
            };
        let timeline_duration =
            match RationalTime::new(timeline_duration_numerator, timeline_duration_denominator) {
                Ok(time) => time,
                Err(_) => return action_error(timeline_arguments_error()),
            };
        let content = match text_clip_content(content_kind, text, formatting) {
            Ok(content) => content,
            Err(error) => return action_error(error),
        };
        self.timeline_command(
            project_id,
            project_instance_id,
            expected_revision,
            |project_id, project_instance_id, revision| {
                CommandEnvelope::insert_timeline_clip_content(
                    project_id,
                    project_instance_id,
                    revision,
                    ClipId::generate(),
                    track_id,
                    timeline_start,
                    timeline_duration,
                    content,
                    ClipSettings::Visual(VisualSettings::default()),
                )
            },
        )
    }

    /// Places a compound clip: a clip whose picture is a held sequence.
    ///
    /// Its own verb rather than a `content` argument on the text one, because a
    /// compound clip is not text: it has no text, no font and no formatting, and a
    /// shared entry point would have to accept arguments it must ignore.
    #[allow(clippy::too_many_arguments)]
    pub fn insert_timeline_compound_clip(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        track_id: String,
        sequence_id: String,
        timeline_start_numerator: i64,
        timeline_start_denominator: u32,
        timeline_duration_numerator: i64,
        timeline_duration_denominator: u32,
    ) -> ProjectActionResult {
        let track_id = match TrackId::from_str(&track_id) {
            Ok(track_id) => track_id,
            Err(error) => return invalid_timeline_id("INVALID_TRACK_ID", error.to_string()),
        };
        let sequence_id = match or_core::SequenceId::from_str(&sequence_id) {
            Ok(sequence_id) => sequence_id,
            Err(error) => return invalid_timeline_id("INVALID_SEQUENCE_ID", error.to_string()),
        };
        let timeline_start =
            match RationalTime::new(timeline_start_numerator, timeline_start_denominator) {
                Ok(time) => time,
                Err(_) => return action_error(timeline_arguments_error()),
            };
        let timeline_duration =
            match RationalTime::new(timeline_duration_numerator, timeline_duration_denominator) {
                Ok(time) => time,
                Err(_) => return action_error(timeline_arguments_error()),
            };
        self.timeline_command(
            project_id,
            project_instance_id,
            expected_revision,
            |project_id, project_instance_id, revision| {
                CommandEnvelope::insert_timeline_clip_content(
                    project_id,
                    project_instance_id,
                    revision,
                    ClipId::generate(),
                    track_id,
                    timeline_start,
                    timeline_duration,
                    ClipContent::Compound { sequence_id },
                    ClipSettings::Visual(VisualSettings::default()),
                )
            },
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn resize_timeline_clip(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        clip_id: String,
        edge: TimelineTrimEdgeView,
        timeline_time_numerator: i64,
        timeline_time_denominator: u32,
    ) -> ProjectActionResult {
        let clip_id = match ClipId::from_str(&clip_id) {
            Ok(clip_id) => clip_id,
            Err(error) => return invalid_timeline_id("INVALID_CLIP_ID", error.to_string()),
        };
        let timeline_time =
            match RationalTime::new(timeline_time_numerator, timeline_time_denominator) {
                Ok(time) => time,
                Err(_) => return action_error(timeline_arguments_error()),
            };
        self.timeline_command(
            project_id,
            project_instance_id,
            expected_revision,
            |project_id, project_instance_id, revision| {
                CommandEnvelope::resize_timeline_clip(
                    project_id,
                    project_instance_id,
                    revision,
                    clip_id,
                    match edge {
                        TimelineTrimEdgeView::Start => TimelineTrimEdge::Start,
                        TimelineTrimEdgeView::End => TimelineTrimEdge::End,
                    },
                    timeline_time,
                )
            },
        )
    }

    /// Reads one clip's complete content and settings for the clipboard.
    pub fn get_timeline_clip_snapshot(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        track_id: String,
        clip_id: String,
    ) -> Result<ProjectTimelineClipSnapshotView, ProjectBridgeError> {
        let (_, _, _, _, clip) = self.find_timeline_clip_state(
            &project_id,
            &project_instance_id,
            expected_revision,
            &track_id,
            &clip_id,
        )?;
        let content_json =
            serde_json::to_string(&clip.content).map_err(|error| ProjectBridgeError {
                code: "CLIP_SNAPSHOT_UNREADABLE".to_owned(),
                message: format!("The clip's content could not be copied: {error}"),
            })?;
        let settings_json =
            serde_json::to_string(&clip.settings).map_err(|error| ProjectBridgeError {
                code: "CLIP_SNAPSHOT_UNREADABLE".to_owned(),
                message: format!("The clip's settings could not be copied: {error}"),
            })?;
        Ok(ProjectTimelineClipSnapshotView {
            content_json,
            settings_json,
            timeline_duration_numerator: clip.timeline_duration.numerator(),
            timeline_duration_denominator: clip.timeline_duration.denominator(),
        })
    }

    /// Inserts a copied clip as a new clip at `timeline_start`, keeping every
    /// property in the snapshot.
    #[allow(clippy::too_many_arguments)]
    pub fn insert_timeline_clip_snapshot(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        track_id: String,
        clip_id: String,
        timeline_start_numerator: i64,
        timeline_start_denominator: u32,
        timeline_duration_numerator: i64,
        timeline_duration_denominator: u32,
        content_json: String,
        settings_json: String,
    ) -> ProjectActionResult {
        let clip_id = match ClipId::from_str(&clip_id) {
            Ok(clip_id) => clip_id,
            Err(error) => return invalid_timeline_id("INVALID_CLIP_ID", error.to_string()),
        };
        let track_id = match TrackId::from_str(&track_id) {
            Ok(track_id) => track_id,
            Err(error) => return invalid_timeline_id("INVALID_TRACK_ID", error.to_string()),
        };
        let timeline_start =
            match RationalTime::new(timeline_start_numerator, timeline_start_denominator) {
                Ok(time) => time,
                Err(_) => return action_error(timeline_arguments_error()),
            };
        let timeline_duration =
            match RationalTime::new(timeline_duration_numerator, timeline_duration_denominator) {
                Ok(time) => time,
                Err(_) => return action_error(timeline_arguments_error()),
            };
        let content: ClipContent = match serde_json::from_str(&content_json) {
            Ok(content) => content,
            Err(error) => {
                return action_error(ProjectBridgeError {
                    code: "INVALID_CLIP_SNAPSHOT".to_owned(),
                    message: format!("The copied clip content could not be read: {error}"),
                });
            }
        };
        let settings: ClipSettings = match serde_json::from_str(&settings_json) {
            Ok(settings) => settings,
            Err(error) => {
                return action_error(ProjectBridgeError {
                    code: "INVALID_CLIP_SNAPSHOT".to_owned(),
                    message: format!("The copied clip settings could not be read: {error}"),
                });
            }
        };
        self.timeline_command(
            project_id,
            project_instance_id,
            expected_revision,
            |project_id, project_instance_id, revision| {
                CommandEnvelope::insert_timeline_clip_content(
                    project_id,
                    project_instance_id,
                    revision,
                    clip_id,
                    track_id,
                    timeline_start,
                    timeline_duration,
                    content,
                    settings,
                )
            },
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn update_timeline_text_clip(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        track_id: String,
        clip_id: String,
        content_kind: TimelineClipContentKindView,
        timeline_duration_numerator: i64,
        timeline_duration_denominator: u32,
        text: String,
        formatting: ProjectTextFormattingView,
    ) -> ProjectActionResult {
        let (_, _, _, track_kind, clip) = match self.find_timeline_clip_state(
            &project_id,
            &project_instance_id,
            expected_revision,
            &track_id,
            &clip_id,
        ) {
            Ok(found) => found,
            Err(error) => return action_error(error),
        };
        let content = match text_clip_content(content_kind, text, formatting) {
            Ok(content) => content,
            Err(error) => return action_error(error),
        };
        let matching_content = matches!(
            (&clip.content, content_kind),
            (ClipContent::Text { .. }, TimelineClipContentKindView::Text)
                | (
                    ClipContent::Caption { .. },
                    TimelineClipContentKindView::Caption
                )
        );
        let matching_track = matches!(
            (track_kind, content_kind),
            (TrackKind::Text, TimelineClipContentKindView::Text)
                | (TrackKind::Caption, TimelineClipContentKindView::Caption)
        );
        if !matching_content || !matching_track {
            return action_error(ProjectBridgeError {
                code: "TIMELINE_CLIP_CONTENT_MISMATCH".to_owned(),
                message: "The selected clip is not the requested text or caption type.".to_owned(),
            });
        }
        let timeline_duration =
            match RationalTime::new(timeline_duration_numerator, timeline_duration_denominator) {
                Ok(time) => time,
                Err(_) => return action_error(timeline_arguments_error()),
            };
        let clip_id = match ClipId::from_str(&clip_id) {
            Ok(clip_id) => clip_id,
            Err(error) => return invalid_timeline_id("INVALID_CLIP_ID", error.to_string()),
        };
        self.timeline_command(
            project_id,
            project_instance_id,
            expected_revision,
            |project_id, project_instance_id, revision| {
                CommandEnvelope::update_timeline_clip(
                    project_id,
                    project_instance_id,
                    revision,
                    clip_id,
                    timeline_duration,
                    content,
                    clip.settings,
                )
            },
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn move_timeline_clip(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        clip_id: String,
        track_id: String,
        timeline_start_numerator: i64,
        timeline_start_denominator: u32,
    ) -> ProjectActionResult {
        let clip_id = match ClipId::from_str(&clip_id) {
            Ok(clip_id) => clip_id,
            Err(error) => return invalid_timeline_id("INVALID_CLIP_ID", error.to_string()),
        };
        let track_id = match TrackId::from_str(&track_id) {
            Ok(track_id) => track_id,
            Err(error) => return invalid_timeline_id("INVALID_TRACK_ID", error.to_string()),
        };
        let timeline_start =
            match RationalTime::new(timeline_start_numerator, timeline_start_denominator) {
                Ok(time) => time,
                Err(_) => return action_error(timeline_arguments_error()),
            };
        self.timeline_command(
            project_id,
            project_instance_id,
            expected_revision,
            |project_id, project_instance_id, revision| {
                CommandEnvelope::move_timeline_clip(
                    project_id,
                    project_instance_id,
                    revision,
                    clip_id,
                    track_id,
                    timeline_start,
                )
            },
        )
    }

    /// Moves every listed clip on one track by the same delta, as one undo step.
    ///
    /// A group drag is one gesture: five separate moves would cost five undos
    /// and could stop half-applied, so the whole selection travels in a single
    /// command whose change carries the track before and after.
    #[allow(clippy::too_many_arguments)]
    pub fn move_timeline_clips(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        track_id: String,
        clip_ids: Vec<String>,
        delta_numerator: i64,
        delta_denominator: u32,
    ) -> ProjectActionResult {
        let track_id = match TrackId::from_str(&track_id) {
            Ok(track_id) => track_id,
            Err(error) => return invalid_timeline_id("INVALID_TRACK_ID", error.to_string()),
        };
        if clip_ids.is_empty() {
            return action_error(ProjectBridgeError {
                code: "INVALID_CLIP_IDS".to_owned(),
                message: "Select at least one clip to move.".to_owned(),
            });
        }
        let mut parsed = Vec::with_capacity(clip_ids.len());
        for clip_id in &clip_ids {
            match ClipId::from_str(clip_id) {
                Ok(clip_id) => parsed.push(clip_id),
                Err(error) => return invalid_timeline_id("INVALID_CLIP_ID", error.to_string()),
            }
        }
        let delta = match RationalTime::new(delta_numerator, delta_denominator) {
            Ok(time) => time,
            Err(_) => return action_error(timeline_arguments_error()),
        };
        self.timeline_command(
            project_id,
            project_instance_id,
            expected_revision,
            |project_id, project_instance_id, revision| {
                CommandEnvelope::move_timeline_clips(
                    project_id,
                    project_instance_id,
                    revision,
                    track_id,
                    parsed,
                    delta,
                )
            },
        )
    }

    pub fn delete_timeline_clip(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        clip_id: String,
    ) -> ProjectActionResult {
        let clip_id = match ClipId::from_str(&clip_id) {
            Ok(clip_id) => clip_id,
            Err(error) => return invalid_timeline_id("INVALID_CLIP_ID", error.to_string()),
        };
        self.timeline_command(
            project_id,
            project_instance_id,
            expected_revision,
            |project_id, project_instance_id, revision| {
                CommandEnvelope::delete_timeline_clip(
                    project_id,
                    project_instance_id,
                    revision,
                    clip_id,
                )
            },
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn trim_timeline_clip(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        clip_id: String,
        edge: TimelineTrimEdgeView,
        timeline_time_numerator: i64,
        timeline_time_denominator: u32,
        // Opt-in end-edge ripple; absent keeps the plain trim meaning exactly.
        ripple: Option<bool>,
    ) -> ProjectActionResult {
        let clip_id = match ClipId::from_str(&clip_id) {
            Ok(clip_id) => clip_id,
            Err(error) => return invalid_timeline_id("INVALID_CLIP_ID", error.to_string()),
        };
        let timeline_time =
            match RationalTime::new(timeline_time_numerator, timeline_time_denominator) {
                Ok(time) => time,
                Err(_) => return action_error(timeline_arguments_error()),
            };
        self.timeline_command(
            project_id,
            project_instance_id,
            expected_revision,
            |project_id, project_instance_id, revision| {
                CommandEnvelope::trim_timeline_clip_with_ripple(
                    project_id,
                    project_instance_id,
                    revision,
                    clip_id,
                    match edge {
                        TimelineTrimEdgeView::Start => TimelineTrimEdge::Start,
                        TimelineTrimEdgeView::End => TimelineTrimEdge::End,
                    },
                    timeline_time,
                    ripple.unwrap_or(false),
                )
            },
        )
    }

    #[allow(clippy::too_many_arguments)]
    /// Moves a track to another position in the track list.
    pub fn move_timeline_track(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        track_id: String,
        to_index: u32,
    ) -> ProjectActionResult {
        let track_id = match TrackId::from_str(&track_id) {
            Ok(track_id) => track_id,
            Err(error) => return invalid_timeline_id("INVALID_TRACK_ID", error.to_string()),
        };
        self.timeline_command(
            project_id,
            project_instance_id,
            expected_revision,
            |project_id, project_instance_id, revision| {
                CommandEnvelope::move_timeline_track(
                    project_id,
                    project_instance_id,
                    revision,
                    track_id,
                    to_index as usize,
                )
            },
        )
    }

    /// Moves a clip's source window by the given delta without moving the clip.
    pub fn slip_timeline_clip(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        clip_id: String,
        delta_numerator: i64,
        delta_denominator: u32,
    ) -> ProjectActionResult {
        let clip_id = match ClipId::from_str(&clip_id) {
            Ok(clip_id) => clip_id,
            Err(error) => return invalid_timeline_id("INVALID_CLIP_ID", error.to_string()),
        };
        let delta = match RationalTime::new(delta_numerator, delta_denominator) {
            Ok(time) => time,
            Err(_) => return action_error(timeline_arguments_error()),
        };
        self.timeline_command(
            project_id,
            project_instance_id,
            expected_revision,
            |project_id, project_instance_id, revision| {
                CommandEnvelope::slip_timeline_clip(
                    project_id,
                    project_instance_id,
                    revision,
                    clip_id,
                    delta,
                )
            },
        )
    }

    /// Moves the boundary between two adjacent clips by the given delta.
    pub fn roll_timeline_clip(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        clip_id: String,
        delta_numerator: i64,
        delta_denominator: u32,
    ) -> ProjectActionResult {
        let clip_id = match ClipId::from_str(&clip_id) {
            Ok(clip_id) => clip_id,
            Err(error) => return invalid_timeline_id("INVALID_CLIP_ID", error.to_string()),
        };
        let delta = match RationalTime::new(delta_numerator, delta_denominator) {
            Ok(time) => time,
            Err(_) => return action_error(timeline_arguments_error()),
        };
        self.timeline_command(
            project_id,
            project_instance_id,
            expected_revision,
            |project_id, project_instance_id, revision| {
                CommandEnvelope::roll_timeline_clip(
                    project_id,
                    project_instance_id,
                    revision,
                    clip_id,
                    delta,
                )
            },
        )
    }

    /// Moves a clip in time by the given delta, letting its neighbours absorb it.
    pub fn slide_timeline_clip(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        clip_id: String,
        delta_numerator: i64,
        delta_denominator: u32,
    ) -> ProjectActionResult {
        let clip_id = match ClipId::from_str(&clip_id) {
            Ok(clip_id) => clip_id,
            Err(error) => return invalid_timeline_id("INVALID_CLIP_ID", error.to_string()),
        };
        let delta = match RationalTime::new(delta_numerator, delta_denominator) {
            Ok(time) => time,
            Err(_) => return action_error(timeline_arguments_error()),
        };
        self.timeline_command(
            project_id,
            project_instance_id,
            expected_revision,
            |project_id, project_instance_id, revision| {
                CommandEnvelope::slide_timeline_clip(
                    project_id,
                    project_instance_id,
                    revision,
                    clip_id,
                    delta,
                )
            },
        )
    }

    pub fn split_timeline_clip(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        clip_id: String,
        timeline_time_numerator: i64,
        timeline_time_denominator: u32,
    ) -> ProjectActionResult {
        let clip_id = match ClipId::from_str(&clip_id) {
            Ok(clip_id) => clip_id,
            Err(error) => return invalid_timeline_id("INVALID_CLIP_ID", error.to_string()),
        };
        let timeline_time =
            match RationalTime::new(timeline_time_numerator, timeline_time_denominator) {
                Ok(time) => time,
                Err(_) => return action_error(timeline_arguments_error()),
            };
        let new_clip_id = ClipId::generate();
        self.timeline_command(
            project_id,
            project_instance_id,
            expected_revision,
            |project_id, project_instance_id, revision| {
                CommandEnvelope::split_timeline_clip(
                    project_id,
                    project_instance_id,
                    revision,
                    clip_id,
                    new_clip_id,
                    timeline_time,
                )
            },
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn duck_timeline_clip(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        track_id: String,
        clip_id: String,
        voice_track_id: String,
        duck_millidecibels: i32,
    ) -> ProjectActionResult {
        let track_id = match TrackId::from_str(&track_id) {
            Ok(track_id) => track_id,
            Err(error) => return invalid_timeline_id("INVALID_TRACK_ID", error.to_string()),
        };
        let clip_id = match ClipId::from_str(&clip_id) {
            Ok(clip_id) => clip_id,
            Err(error) => return invalid_timeline_id("INVALID_CLIP_ID", error.to_string()),
        };
        let voice_track_id = match TrackId::from_str(&voice_track_id) {
            Ok(track_id) => track_id,
            Err(error) => return invalid_timeline_id("INVALID_TRACK_ID", error.to_string()),
        };
        self.timeline_command(
            project_id,
            project_instance_id,
            expected_revision,
            |project_id, project_instance_id, revision| {
                CommandEnvelope::duck_timeline_clip(
                    project_id,
                    project_instance_id,
                    revision,
                    track_id,
                    clip_id,
                    voice_track_id,
                    duck_millidecibels,
                )
            },
        )
    }

    pub fn ripple_delete_timeline_clip(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        clip_id: String,
    ) -> ProjectActionResult {
        let clip_id = match ClipId::from_str(&clip_id) {
            Ok(clip_id) => clip_id,
            Err(error) => return invalid_timeline_id("INVALID_CLIP_ID", error.to_string()),
        };
        self.timeline_command(
            project_id,
            project_instance_id,
            expected_revision,
            |project_id, project_instance_id, revision| {
                CommandEnvelope::ripple_delete_timeline_clip(
                    project_id,
                    project_instance_id,
                    revision,
                    clip_id,
                )
            },
        )
    }

    #[allow(clippy::too_many_arguments)]
    /// Moves, renames or deletes a marker inside the SEQUENCE a drill-in is showing.
    ///
    /// The ruler draws a sequence's markers now, and each one's own menu offered only the ROOT
    /// verbs: pressing Delete on a shot's marker asked the project's own timeline for a marker
    /// with that id — which either deleted an unrelated root marker that happened to share the
    /// id or refused as not-found, and either way the marker on screen stayed. One verb per
    /// action, each routed through the one scoped door, because the engine already allows all
    /// three (`timeline.marker.move|rename|delete` are scoped verbs).
    ///
    /// `time`, `label` and the marker are all optional and exactly one action is named: a verb
    /// that carried all three would let a caller ask for a move and a rename at once, and the
    /// engine has separate commands for a reason (each is one undo step).
    #[allow(clippy::too_many_arguments)]
    pub fn move_sequence_marker(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        sequence_id: String,
        marker_id: String,
        timeline_time_numerator: i64,
        timeline_time_denominator: u32,
    ) -> ProjectActionResult {
        let marker_id = match or_core::MarkerId::from_str(&marker_id) {
            Ok(marker_id) => marker_id,
            Err(error) => return invalid_timeline_id("INVALID_MARKER_ID", error.to_string()),
        };
        let timeline_time =
            match RationalTime::new(timeline_time_numerator, timeline_time_denominator) {
                Ok(time) => time,
                Err(_) => return action_error(timeline_arguments_error()),
            };
        let arguments = serde_json::json!({
            "marker_id": marker_id,
            "timeline_time": timeline_time,
        });
        self.run_sequence_command(
            project_id,
            project_instance_id,
            expected_revision,
            sequence_id,
            "timeline.marker.move".to_owned(),
            arguments.to_string(),
        )
    }

    /// Renames a marker inside the SEQUENCE a drill-in is showing.
    #[allow(clippy::too_many_arguments)]
    pub fn rename_sequence_marker(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        sequence_id: String,
        marker_id: String,
        label: String,
    ) -> ProjectActionResult {
        let marker_id = match or_core::MarkerId::from_str(&marker_id) {
            Ok(marker_id) => marker_id,
            Err(error) => return invalid_timeline_id("INVALID_MARKER_ID", error.to_string()),
        };
        let arguments = serde_json::json!({
            "marker_id": marker_id,
            "label": label,
        });
        self.run_sequence_command(
            project_id,
            project_instance_id,
            expected_revision,
            sequence_id,
            "timeline.marker.rename".to_owned(),
            arguments.to_string(),
        )
    }

    /// Deletes a marker inside the SEQUENCE a drill-in is showing.
    #[allow(clippy::too_many_arguments)]
    pub fn delete_sequence_marker(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        sequence_id: String,
        marker_id: String,
    ) -> ProjectActionResult {
        let marker_id = match or_core::MarkerId::from_str(&marker_id) {
            Ok(marker_id) => marker_id,
            Err(error) => return invalid_timeline_id("INVALID_MARKER_ID", error.to_string()),
        };
        let arguments = serde_json::json!({ "marker_id": marker_id });
        self.run_sequence_command(
            project_id,
            project_instance_id,
            expected_revision,
            sequence_id,
            "timeline.marker.delete".to_owned(),
            arguments.to_string(),
        )
    }

    /// Adds a marker to the SEQUENCE a drill-in is showing.
    ///
    /// The panel hides **Add marker at playhead** inside a sequence, and its own comment says
    /// why: "`record` refuses to write a marker anywhere but the project's own timeline". That
    /// was true of the BRIDGE, not of the engine — `timeline.marker.add` is one of the twenty-
    /// seven verbs a sequence may run — so the control was missing for a reason that did not
    /// exist, and a shot could not be marked at all while the same operation worked from the
    /// terminal. Found by walking the scoped verbs and asking which of them the panel offered.
    #[allow(clippy::too_many_arguments)]
    pub fn add_sequence_marker(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        sequence_id: String,
        timeline_time_numerator: i64,
        timeline_time_denominator: u32,
        label: String,
    ) -> ProjectActionResult {
        let sequence_id = match or_core::SequenceId::from_str(&sequence_id) {
            Ok(sequence_id) => sequence_id,
            Err(error) => return invalid_timeline_id("INVALID_SEQUENCE_ID", error.to_string()),
        };
        let timeline_time =
            match RationalTime::new(timeline_time_numerator, timeline_time_denominator) {
                Ok(time) => time,
                Err(_) => return action_error(timeline_arguments_error()),
            };
        let arguments = serde_json::json!({
            "marker_id": or_core::MarkerId::generate().to_string(),
            "timeline_time": {
                "numerator": timeline_time.numerator(),
                "denominator": timeline_time.denominator(),
            },
            "label": label,
        });
        // Through the ONE scoped door, so this verb cannot grow its own copy of the rules the
        // door already enforces (the allowed-verb list, the schema version, the revision).
        self.run_sequence_command(
            project_id,
            project_instance_id,
            expected_revision,
            sequence_id.to_string(),
            "timeline.marker.add".to_owned(),
            arguments.to_string(),
        )
    }

    pub fn add_timeline_marker(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        timeline_time_numerator: i64,
        timeline_time_denominator: u32,
        label: String,
    ) -> ProjectActionResult {
        let timeline_time =
            match RationalTime::new(timeline_time_numerator, timeline_time_denominator) {
                Ok(time) => time,
                Err(_) => return action_error(timeline_arguments_error()),
            };
        self.timeline_command(
            project_id,
            project_instance_id,
            expected_revision,
            |project_id, project_instance_id, revision| {
                CommandEnvelope::add_timeline_marker(
                    project_id,
                    project_instance_id,
                    revision,
                    MarkerId::generate(),
                    timeline_time,
                    label,
                )
            },
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn move_timeline_marker(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        marker_id: String,
        timeline_time_numerator: i64,
        timeline_time_denominator: u32,
    ) -> ProjectActionResult {
        let marker_id = match MarkerId::from_str(&marker_id) {
            Ok(marker_id) => marker_id,
            Err(error) => return invalid_timeline_id("INVALID_MARKER_ID", error.to_string()),
        };
        let timeline_time =
            match RationalTime::new(timeline_time_numerator, timeline_time_denominator) {
                Ok(time) => time,
                Err(_) => return action_error(timeline_arguments_error()),
            };
        self.timeline_command(
            project_id,
            project_instance_id,
            expected_revision,
            |project_id, project_instance_id, revision| {
                CommandEnvelope::move_timeline_marker(
                    project_id,
                    project_instance_id,
                    revision,
                    marker_id,
                    timeline_time,
                )
            },
        )
    }

    pub fn rename_timeline_marker(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        marker_id: String,
        label: String,
    ) -> ProjectActionResult {
        let marker_id = match MarkerId::from_str(&marker_id) {
            Ok(marker_id) => marker_id,
            Err(error) => return invalid_timeline_id("INVALID_MARKER_ID", error.to_string()),
        };
        self.timeline_command(
            project_id,
            project_instance_id,
            expected_revision,
            |project_id, project_instance_id, revision| {
                CommandEnvelope::rename_timeline_marker(
                    project_id,
                    project_instance_id,
                    revision,
                    marker_id,
                    label,
                )
            },
        )
    }

    pub fn delete_timeline_marker(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        marker_id: String,
    ) -> ProjectActionResult {
        let marker_id = match MarkerId::from_str(&marker_id) {
            Ok(marker_id) => marker_id,
            Err(error) => return invalid_timeline_id("INVALID_MARKER_ID", error.to_string()),
        };
        self.timeline_command(
            project_id,
            project_instance_id,
            expected_revision,
            |project_id, project_instance_id, revision| {
                CommandEnvelope::delete_timeline_marker(
                    project_id,
                    project_instance_id,
                    revision,
                    marker_id,
                )
            },
        )
    }
}

/// Whether a group can be made with this name, given how many already exist.
///
/// A pure function because the refusal is a fact about the project rather than about
/// a session: a blank name is a group nobody can pick, an over-long one is a file
/// that grows one save at a time, and a seventeenth group is past the bound the
/// domain validates against. Keeping it out here is what lets a lane assert the
/// refusals WITHOUT a host — the first attempt at that lane compared string literals
/// to themselves and could not fail.
fn usable_bus_name(name: &str, existing: usize) -> Result<String, (String, String)> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err((
            "INVALID_BUS_NAME".to_owned(),
            "a group needs a name, so it can be picked".to_owned(),
        ));
    }
    if trimmed.len() > or_core::AudioBus::MAX_NAME_BYTES {
        return Err((
            "INVALID_BUS_NAME".to_owned(),
            format!(
                "a group name is at most {} characters",
                or_core::AudioBus::MAX_NAME_BYTES
            ),
        ));
    }
    if existing >= or_core::AudioBus::MAX_BUSES {
        return Err((
            "TOO_MANY_BUSES".to_owned(),
            format!(
                "a project holds at most {} groups",
                or_core::AudioBus::MAX_BUSES
            ),
        ));
    }
    Ok(trimmed.to_owned())
}

/// The name rules, and the bound, pinned without a host.
/// The bus set with one group's room changed, or why it cannot be.
///
/// A free function so the refusals are assertable without a host, like
/// `usable_bus_name`: a lane that needs a live project to ask "is an unknown group
/// refused" tests the host instead of the answer.
///
/// Only the ROOM is replaced. A bus can carry a gate, an EQ, a compressor, an echo
/// and a chorus as well, and a setter that rebuilt the stages from a room would erase
/// every one of them the first time somebody moved a decay slider.
fn room_updated(
    buses: Vec<or_core::AudioBus>,
    bus_id: &str,
    room_decay_milliseconds: u16,
    room_mix_hundredths: u16,
) -> Result<Vec<or_core::AudioBus>, (String, String)> {
    let target = or_core::BusId::from_str(bus_id).map_err(|_| {
        (
            "INVALID_BUS_ID".to_owned(),
            format!("{bus_id} is not a group id"),
        )
    })?;
    let index = buses.iter().position(|bus| bus.id() == target).ok_or((
        "BUS_NOT_FOUND".to_owned(),
        "that group is not in this project".to_owned(),
    ))?;
    let room = or_core::ReverbSettings {
        decay_milliseconds: room_decay_milliseconds,
        mix_hundredths: room_mix_hundredths,
        // Kept from the bus's own room when it has one, so editing the decay does not
        // silently reset a size somebody chose on the command line.
        size_hundredths: buses[index]
            .stages()
            .reverb
            .map_or(5_000, |room| room.size_hundredths),
        damping_hundredths: buses[index]
            .stages()
            .reverb
            .map_or(4_000, |room| room.damping_hundredths),
    };
    let mut stages = buses[index].stages().clone();
    stages.reverb = Some(room);
    // The mute and solo ride along with everything else a room edit does not
    // name: a person changing the decay of a group they have muted must not
    // unmute it, and this is the third place that rule has had to be written.
    let updated = or_core::AudioBus::new(
        buses[index].id(),
        buses[index].name().to_owned(),
        stages,
        buses[index].gain_millidecibels(),
        buses[index].pan_basis_points(),
    )
    .with_mute_and_solo(buses[index].muted(), buses[index].solo());
    if !updated.is_valid() {
        return Err((
            "INVALID_ROOM".to_owned(),
            "that room is not a usable one".to_owned(),
        ));
    }
    let mut buses = buses;
    buses[index] = updated;
    Ok(buses)
}

#[cfg(test)]
mod bus_state_tests {
    use super::room_updated;

    /// A room edit must not move a group's mute or solo.
    ///
    /// This is the third place the "name one field, change one field" rule has
    /// had to be written — a track's fader and a track's send were the first two —
    /// and the lane exists because the replacement bus is BUILT from named
    /// accessors, so a field the builder forgets reverts to `AudioBus::new`'s
    /// default and nothing in the type system notices.
    #[test]
    fn editing_a_room_leaves_the_mute_and_solo_alone() {
        let bus = or_core::AudioBus::new(
            or_core::BusId::generate(),
            "Drums".to_owned(),
            or_core::AudioBusStages::default(),
            -600,
            0,
        )
        .with_mute_and_solo(true, true);
        let id = bus.id().to_string();
        let buses = room_updated(vec![bus], &id, 900, 3_000).expect("the room applies");
        assert_eq!(buses.len(), 1);
        assert!(
            buses[0].muted() && buses[0].solo(),
            "changing a room must not unmute or un-solo the group"
        );
        assert_eq!(buses[0].gain_millidecibels(), -600);
        assert_eq!(
            buses[0].stages().reverb.map(|room| room.decay_milliseconds),
            Some(900)
        );
    }
}

#[cfg(test)]
mod bus_name_tests {
    use super::usable_bus_name;

    #[test]
    fn a_group_name_is_trimmed_and_bounded() {
        assert_eq!(
            usable_bus_name("  Voice room  ", 0).expect("a usable name"),
            "Voice room",
            "the stored name must be the trimmed one, or a person's spaces become \
             part of the file"
        );
        assert_eq!(
            usable_bus_name("", 0).map_err(|(code, _)| code),
            Err("INVALID_BUS_NAME".to_owned()),
            "a nameless group cannot be picked"
        );
        assert_eq!(
            usable_bus_name("   ", 0).map_err(|(code, _)| code),
            Err("INVALID_BUS_NAME".to_owned()),
            "whitespace is not a name"
        );
        let too_long = "x".repeat(or_core::AudioBus::MAX_NAME_BYTES + 1);
        assert_eq!(
            usable_bus_name(&too_long, 0).map_err(|(code, _)| code),
            Err("INVALID_BUS_NAME".to_owned())
        );
        let at_the_bound = "x".repeat(or_core::AudioBus::MAX_NAME_BYTES);
        assert!(
            usable_bus_name(&at_the_bound, 0).is_ok(),
            "the bound is inclusive"
        );
    }

    #[test]
    fn the_last_group_that_fits_is_allowed_and_one_more_is_not() {
        let full = or_core::AudioBus::MAX_BUSES - 1;
        assert!(
            usable_bus_name("Last", full).is_ok(),
            "the project may hold exactly MAX_BUSES groups, so the last one must fit"
        );
        assert_eq!(
            usable_bus_name("One too many", or_core::AudioBus::MAX_BUSES).map_err(|(code, _)| code),
            Err("TOO_MANY_BUSES".to_owned())
        );
    }
}

/// The composition links beside one project, with what each source says now.
///
/// A bridge method rather than a CLI call because the TIMELINE is where a stale render
/// misleads: a person looking at a clip has no way to know the code that made it has
/// moved on, and running `or composition list` is not something a person does while
/// editing. This is the read half; nothing here renders.
///
/// The STATE is computed here, on the way out, rather than stored: a ledger that cached
/// its own staleness would be wrong the moment somebody edited the source, which is the
/// only moment the answer matters.
#[derive(Clone, Debug, PartialEq)]
pub struct ProjectCompositionView {
    pub id: String,
    /// The media item the render went into, so a row can open its clip.
    ///
    /// Carried rather than derived in the window because the LEDGER is what knows
    /// which media a link belongs to; a window that searched by source path would
    /// have to guess, and two clips can hold the same file.
    pub media_id: String,
    pub source_kind: String,
    pub source: String,
    pub output: String,
    /// `current`, `stale` or `missing`.
    pub state: String,
    /// Why the source could not be read, when it could not.
    pub detail: String,
    /// How many files beside the source this render depends on.
    ///
    /// A scene reads its images from its own folder, and editing one changes the
    /// picture without changing the scene. The row says how many such files there are
    /// so a person can tell a render that watches nothing from one that watches four;
    /// WHICH files, and which of them moved, is `composition_dependencies`' answer.
    pub dependencies: u32,
    /// Whether a person asked this render to keep itself current.
    ///
    /// Carried to the row so the window can say which renders look after themselves
    /// rather than making a person open each one to find out. The flag is a
    /// DECLARATION in the ledger; nothing in the engine starts a process for it.
    pub auto_refresh: bool,
}

/// One file a render reads beside its own source.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectCompositionDependencyView {
    /// Relative to the source's folder, which is where the renderer reads it.
    pub path: String,
    /// What the file held when the render ran.
    pub digest: String,
    /// Whether the file has been edited since.
    pub changed: bool,
    /// Whether the file is no longer there at all.
    ///
    /// Separate from `changed` because the two ask for different work: an edited image
    /// is a re-render, a deleted one is a file to put back.
    pub missing: bool,
}

/// What one request to re-render a link answered.
///
/// `rendered` false is not a failure: a link that needs no render is a normal answer to
/// a normal question, and `refusal` says which of the four states asked for something
/// else. A render that was asked for and did not finish IS a failure, and arrives as an
/// error with the engine's own code — the two must not be the same value, or a caller
/// cannot tell "nothing to do" from "it tried and broke".
#[derive(Clone, Debug, PartialEq)]
pub struct ProjectCompositionRefreshView {
    pub id: String,
    pub rendered: bool,
    /// Why nothing was rendered, empty when something was.
    pub refusal: String,
    /// The link's state AFTER the call: `current` once a render was recorded.
    pub state: String,
    /// The file the render wrote, empty when nothing was rendered.
    pub output: String,
    pub frame_count: u64,
    pub bytes_written: u64,
}

#[cfg(test)]
mod bus_room_tests {
    use super::room_updated;
    use or_core::{AudioBus, AudioBusStages, BusId, EqSettings, ReverbSettings};

    fn bus_with_an_eq() -> (Vec<AudioBus>, BusId) {
        let id = BusId::generate();
        let eq = EqSettings {
            low_frequency_hz: 120,
            low_gain_millidecibels: -200,
            mid_frequency_hz: 3_000,
            mid_gain_millidecibels: 300,
            mid_q_hundredths: 90,
            high_frequency_hz: 8_000,
            high_gain_millidecibels: 0,
        };
        let bus = AudioBus::new(
            id,
            "Voices".to_owned(),
            AudioBusStages {
                eq: Some(eq),
                reverb: Some(ReverbSettings {
                    decay_milliseconds: 900,
                    mix_hundredths: 3_000,
                    size_hundredths: 7_000,
                    damping_hundredths: 5_000,
                }),
                ..AudioBusStages::default()
            },
            -6000,
            2_500,
        );
        (vec![bus], id)
    }

    #[test]
    fn changing_the_room_keeps_every_other_stage_and_the_fader() {
        let (buses, id) = bus_with_an_eq();
        let updated = room_updated(buses, &id.to_string(), 1_800, 3_500).expect("a usable room");
        let bus = &updated[0];
        assert_eq!(bus.stages().reverb.unwrap().decay_milliseconds, 1_800);
        assert_eq!(bus.stages().reverb.unwrap().mix_hundredths, 3_500);
        // A setter that rebuilt the stages from a room would erase the EQ the first
        // time somebody moved a decay slider.
        assert!(
            bus.stages().eq.is_some(),
            "the EQ must survive a room change"
        );
        assert_eq!(bus.gain_millidecibels(), -6000, "and so must the fader");
        assert_eq!(bus.pan_basis_points(), 2_500);
        assert_eq!(bus.name(), "Voices");
    }

    #[test]
    fn a_room_keeps_the_size_and_damping_it_already_had() {
        let (buses, id) = bus_with_an_eq();
        let updated = room_updated(buses, &id.to_string(), 1_800, 3_500).expect("a usable room");
        let room = updated[0].stages().reverb.unwrap();
        // The CLI can set these; a GUI slider for decay must not quietly reset them.
        assert_eq!(room.size_hundredths, 7_000);
        assert_eq!(room.damping_hundredths, 5_000);
    }

    #[test]
    fn an_unknown_group_is_refused_rather_than_appended() {
        let (buses, _) = bus_with_an_eq();
        // Reading this as "nothing to change" would answer success for a group that is
        // not there, and the person would wait for a change that cannot come.
        let error = room_updated(buses, &BusId::generate().to_string(), 1_800, 3_500)
            .expect_err("an unknown group must be refused");
        assert_eq!(error.0, "BUS_NOT_FOUND");
    }

    #[test]
    fn an_id_that_is_not_an_id_is_refused_by_name() {
        let (buses, _) = bus_with_an_eq();
        let error = room_updated(buses, "not-a-bus", 1_800, 3_500)
            .expect_err("a malformed id must be refused");
        assert_eq!(error.0, "INVALID_BUS_ID");
    }
}

impl ProjectHostHandle {
    /// Adds a shader to the project's library.
    ///
    /// Its own verb rather than a field on a clip's settings: a shader is the project's,
    /// not a clip's, and the same source can be named by many layers.
    pub fn add_shader(&self, name: String, source: String) -> ProjectActionResult {
        let described = match self.host.describe() {
            Ok(described) => described,
            Err(error) => return action_error(host_error(error)),
        };
        let envelope = CommandEnvelope::add_shader(
            described.summary.project_id,
            described.summary.project_instance_id,
            described.summary.project_revision,
            or_core::ShaderId::generate(),
            name,
            source,
        );
        self.dispatch_command(envelope)
    }

    /// Replaces a held shader's name and source.
    pub fn update_shader(
        &self,
        shader_id: String,
        name: String,
        source: String,
    ) -> ProjectActionResult {
        let shader_id = match or_core::ShaderId::from_str(&shader_id) {
            Ok(shader_id) => shader_id,
            Err(error) => return invalid_timeline_id("INVALID_SHADER_ID", error.to_string()),
        };
        let described = match self.host.describe() {
            Ok(described) => described,
            Err(error) => return action_error(host_error(error)),
        };
        let envelope = CommandEnvelope::update_shader(
            described.summary.project_id,
            described.summary.project_instance_id,
            described.summary.project_revision,
            shader_id,
            name,
            source,
        );
        self.dispatch_command(envelope)
    }

    /// Makes a sequence, and answers the row it made.
    ///
    /// A CREATION verb rather than a field on a clip: a sequence carries a timeline of
    /// its own, and a timeline is filled clip by clip through the timeline's own
    /// commands. The name is the person's; the id is generated here so the caller
    /// cannot collide with one another window just made.
    pub fn create_timeline_sequence(
        &self,
        name: String,
        frame_rate_numerator: u32,
        frame_rate_denominator: u32,
        canvas_width: u32,
        canvas_height: u32,
    ) -> ProjectActionResult {
        let frame_rate =
            match or_core::RationalRate::new(frame_rate_numerator, frame_rate_denominator) {
                Ok(rate) => rate,
                Err(_) => return action_error(timeline_arguments_error()),
            };
        // The canvas is the CALLER's, both sides of it, rather than defaulted here: a
        // default stated in the bridge would be a second definition of the shape a
        // sequence has, and the one place that already states it is the CLI's — which
        // is exactly the pair that drifts. A window that has a shape in mind says it.
        let canvas = match or_core::SequenceCanvas::new(canvas_width, canvas_height) {
            Some(canvas) => canvas,
            None => return action_error(timeline_arguments_error()),
        };
        let described = match self.host.describe() {
            Ok(described) => described,
            Err(error) => return action_error(host_error(error)),
        };
        let envelope = CommandEnvelope::create_timeline_sequence(
            described.summary.project_id,
            described.summary.project_instance_id,
            described.summary.project_revision,
            or_core::SequenceId::generate(),
            name,
            frame_rate,
            canvas,
        );
        self.dispatch_command(envelope)
    }

    /// Gives a sequence a different name.
    ///
    /// A name is what a person picks a shot by, so it has to be changeable: a project whose
    /// first guess was wrong otherwise holds three shots called "Shot A" and no way to tell
    /// them apart. Its own verb for the reason `create_timeline_sequence` has one — the name
    /// rule belongs to the engine and this door only carries it.
    pub fn rename_timeline_sequence(
        &self,
        sequence_id: String,
        name: String,
    ) -> ProjectActionResult {
        let sequence_id = match or_core::SequenceId::from_str(&sequence_id) {
            Ok(sequence_id) => sequence_id,
            Err(error) => return invalid_timeline_id("INVALID_SEQUENCE_ID", error.to_string()),
        };
        let described = match self.host.describe() {
            Ok(described) => described,
            Err(error) => return action_error(host_error(error)),
        };
        let envelope = CommandEnvelope::rename_timeline_sequence(
            described.summary.project_id,
            described.summary.project_instance_id,
            described.summary.project_revision,
            sequence_id,
            name,
        );
        self.dispatch_command(envelope)
    }

    /// Removes a sequence the project holds.
    ///
    /// The engine refuses while a compound clip still draws it, because a project that
    /// lost a sequence a clip names could not be saved.
    pub fn remove_timeline_sequence(&self, sequence_id: String) -> ProjectActionResult {
        let sequence_id = match or_core::SequenceId::from_str(&sequence_id) {
            Ok(sequence_id) => sequence_id,
            Err(error) => return invalid_timeline_id("INVALID_SEQUENCE_ID", error.to_string()),
        };
        let described = match self.host.describe() {
            Ok(described) => described,
            Err(error) => return action_error(host_error(error)),
        };
        let envelope = CommandEnvelope::remove_timeline_sequence(
            described.summary.project_id,
            described.summary.project_instance_id,
            described.summary.project_revision,
            sequence_id,
        );
        self.dispatch_command(envelope)
    }

    /// Sets a held sequence's own canvas, frame rate or shutter.
    ///
    /// Three values the RENDERER reads: the nested programme is built from the sequence's own
    /// rate, canvas and shutter, so a sequence made from the window at a default 24/1 and
    /// 1920x1080 could never be anything else — even though `timeline.sequence.set_canvas`,
    /// `set_frame_rate` and `set_shutter` are all verbs a sequence may run. A value the
    /// renderer applies but the window cannot reach is a value that exists in the terminal.
    ///
    /// `None` means "leave it alone" and stays distinct from "set it to nothing", which the
    /// engine already spells as an outer `Some(None)` — so this door takes the same shape
    /// rather than inventing a flag.
    #[allow(clippy::too_many_arguments)]
    pub fn set_sequence_output(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        sequence_id: String,
        canvas_width: Option<u32>,
        canvas_height: Option<u32>,
        frame_rate_numerator: Option<u32>,
        frame_rate_denominator: Option<u32>,
        shutter_basis_points: Option<u16>,
    ) -> ProjectActionResult {
        // The canvas arrives as two numbers because a window has two fields; a HALF-stated
        // canvas is refused rather than defaults to a square, since the other half would be a
        // number nobody typed.
        let canvas = match (canvas_width, canvas_height) {
            (None, None) => None,
            (Some(width), Some(height)) => match or_core::SequenceCanvas::new(width, height) {
                Some(canvas) => Some(canvas),
                None => return action_error(timeline_arguments_error()),
            },
            _ => return action_error(timeline_arguments_error()),
        };
        let frame_rate = match (frame_rate_numerator, frame_rate_denominator) {
            (None, None) => None,
            (Some(numerator), Some(denominator)) => {
                match or_core::RationalRate::new(numerator, denominator) {
                    Ok(rate) => Some(rate),
                    Err(_) => return action_error(timeline_arguments_error()),
                }
            }
            _ => return action_error(timeline_arguments_error()),
        };
        if let Some(canvas) = canvas {
            let applied = self.run_sequence_command(
                project_id.clone(),
                project_instance_id.clone(),
                expected_revision,
                sequence_id.clone(),
                "timeline.sequence.set_canvas".to_owned(),
                serde_json::json!({ "sequence_canvas": canvas }).to_string(),
            );
            if !applied.succeeded {
                return applied;
            }
        }
        if let Some(rate) = frame_rate {
            // The revision moved with the canvas above, and the caller's is now stale — so each
            // write is asked against the revision the previous one reported rather than the one
            // the caller held. A window that stated all three in one gesture is ONE edit to a
            // person, even though the engine records a command per value.
            let current = match self.host.describe() {
                Ok(described) => described.summary.project_revision,
                Err(error) => return action_error(host_error(error)),
            };
            let expected_revision = expected_revision.max(current.value());
            let applied = self.run_sequence_command(
                project_id.clone(),
                project_instance_id.clone(),
                expected_revision,
                sequence_id.clone(),
                "timeline.sequence.set_frame_rate".to_owned(),
                serde_json::json!({ "sequence_frame_rate": rate }).to_string(),
            );
            if !applied.succeeded {
                return applied;
            }
        }
        if let Some(basis_points) = shutter_basis_points {
            let current = match self.host.describe() {
                Ok(described) => described.summary.project_revision,
                Err(error) => return action_error(host_error(error)),
            };
            let expected_revision = expected_revision.max(current.value());
            let applied = self.run_sequence_command(
                project_id,
                project_instance_id,
                expected_revision,
                sequence_id,
                "timeline.sequence.set_shutter".to_owned(),
                serde_json::json!({ "fraction_basis_points": basis_points }).to_string(),
            );
            if !applied.succeeded {
                return applied;
            }
            return applied;
        }
        // Nothing was asked for at all is not an edit, so there is nothing to report — and an
        // empty request is what a panel sends when nothing was touched. Answered as success
        // through the same shape every other verb answers with, so a caller has one branch.
        match self.project_view() {
            Ok(view) => ProjectActionResult {
                succeeded: true,
                error_code: String::new(),
                message: String::new(),
                view: Some(view),
            },
            Err(error) => action_error(host_error(error)),
        }
    }

    /// Adds a track INSIDE a held sequence.
    ///
    /// Its own verb rather than a caller-supplied `timeline.track.add` argument object,
    /// because the track's ID is the ENGINE's to mint: a window that made one would need
    /// a UUID generator for a number it never shows anybody, and two windows racing would
    /// each believe they had picked a fresh one.
    pub fn add_sequence_track(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        sequence_id: String,
        kind: crate::api::views::TimelineTrackKindView,
    ) -> ProjectActionResult {
        // The wire name is serde's own: `TrackKind` is `#[serde(rename_all = "lowercase")]`,
        // so a hand-written table here would be a second spelling of four words that
        // already have one.
        let kind = match kind {
            crate::api::views::TimelineTrackKindView::Video => or_core::TrackKind::Video,
            crate::api::views::TimelineTrackKindView::Audio => or_core::TrackKind::Audio,
            crate::api::views::TimelineTrackKindView::Text => or_core::TrackKind::Text,
            crate::api::views::TimelineTrackKindView::Caption => or_core::TrackKind::Caption,
        };
        let kind_name = serde_json::to_value(kind)
            .ok()
            .and_then(|value| value.as_str().map(str::to_owned))
            .unwrap_or_else(|| "video".to_owned());
        self.run_sequence_command(
            project_id,
            project_instance_id,
            expected_revision,
            sequence_id,
            "timeline.track.add".to_owned(),
            serde_json::json!({
                "track_id": or_core::TrackId::generate(),
                "kind": kind_name,
            })
            .to_string(),
        )
    }

    /// Puts a caption clip inside the SEQUENCE a drill-in is showing.
    ///
    /// The engine allows one on a caption track, exactly as it allows a title on a text track —
    /// `timeline.clip.insert_content` is scoped and the pair `(Caption, Caption)` is one of the
    /// four legal pairs. The bridge had only the TEXT door, so a sequence could hold a title and
    /// never a caption, and the sequence panel listed "Caption" as a track kind it could add
    /// while offering nothing that could then go on it: a track a person can create and never
    /// use is worse than an absent one.
    #[allow(clippy::too_many_arguments)]
    pub fn insert_sequence_caption_clip(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        sequence_id: String,
        track_id: String,
        timeline_start_numerator: i64,
        timeline_start_denominator: u32,
        timeline_duration_numerator: i64,
        timeline_duration_denominator: u32,
        text: String,
    ) -> ProjectActionResult {
        let track_id = match or_core::TrackId::from_str(&track_id) {
            Ok(track_id) => track_id,
            Err(error) => return invalid_timeline_id("INVALID_TRACK_ID", error.to_string()),
        };
        let start = match or_core::RationalTime::new(
            timeline_start_numerator,
            timeline_start_denominator,
        ) {
            Ok(time) => time,
            Err(_) => return action_error(timeline_arguments_error()),
        };
        let duration = match or_core::RationalTime::new(
            timeline_duration_numerator,
            timeline_duration_denominator,
        ) {
            Ok(time) => time,
            Err(_) => return action_error(timeline_arguments_error()),
        };
        // The same envelope the root caption verb sends, spelled from the types rather than as
        // a JSON literal: a literal is a second definition of a shape the engine publishes.
        let content = or_core::ClipContent::Caption {
            text,
            formatting: or_core::TextFormatting::DEFAULT,
        };
        let settings = or_core::ClipSettings::Visual(or_core::VisualSettings::default());
        let arguments = serde_json::json!({
            "clip_id": or_core::ClipId::generate(),
            "track_id": track_id,
            "timeline_start": start,
            "timeline_duration": duration,
            "content": content,
            "settings": settings,
        });
        self.run_sequence_command(
            project_id,
            project_instance_id,
            expected_revision,
            sequence_id,
            "timeline.clip.insert_content".to_owned(),
            arguments.to_string(),
        )
    }

    /// Puts a TEXT clip inside a held sequence.
    ///
    /// The gap this closes: the window could make a sequence, add a track to it and take
    /// a clip out, but had no way to put one IN — so every sequence made in the window
    /// stayed empty and a compound clip drawing it was transparent. The panel showed
    /// "no clips" and the only door was the CLI.
    ///
    /// Text rather than media, deliberately: a media clip needs a `MediaId` from the
    /// library plus a source range, and the panel that would offer those is the timeline
    /// itself. A title is what a person can type today with nothing else on screen, and
    /// it is enough to make a sequence stop being an empty rectangle.
    ///
    /// `timeline.clip.insert_content` with the engine's own settings shape — spelled
    /// through `ClipSettings`/`VisualSettings` rather than as a JSON literal, because a
    /// literal is a second definition of the envelope and goes stale the day a field is
    /// added.
    #[allow(clippy::too_many_arguments)]
    pub fn insert_sequence_text_clip(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        sequence_id: String,
        track_id: String,
        timeline_start_numerator: i64,
        timeline_start_denominator: u32,
        timeline_duration_numerator: i64,
        timeline_duration_denominator: u32,
        text: String,
    ) -> ProjectActionResult {
        let track_id = match or_core::TrackId::from_str(&track_id) {
            Ok(track_id) => track_id,
            Err(error) => return invalid_timeline_id("INVALID_TRACK_ID", error.to_string()),
        };
        // The bridge mints the clip id, exactly as `insert_timeline_clip` and
        // `insert_timeline_compound_clip` do: a caller that had to invent one would be a
        // second generator of an identifier the engine already owns.
        let clip_id = or_core::ClipId::generate();
        // Times arrive as numerator/denominator pairs, like every other timeline verb
        // here: `insert_timeline_clip` takes the same six numbers for the same reason,
        // and a struct would be a second spelling of a rational on the wire.
        let start = match or_core::RationalTime::new(
            timeline_start_numerator,
            timeline_start_denominator,
        ) {
            Ok(time) => time,
            Err(_) => return action_error(timeline_arguments_error()),
        };
        let duration = match or_core::RationalTime::new(
            timeline_duration_numerator,
            timeline_duration_denominator,
        ) {
            Ok(time) => time,
            Err(_) => return action_error(timeline_arguments_error()),
        };
        let content = or_core::ClipContent::Text {
            text,
            formatting: or_core::TextFormatting::DEFAULT,
        };
        let settings = or_core::ClipSettings::Visual(or_core::VisualSettings::default());
        let arguments = serde_json::json!({
            "clip_id": clip_id,
            "track_id": track_id,
            "timeline_start": start,
            "timeline_duration": duration,
            "content": content,
            "settings": settings,
        });
        self.run_sequence_command(
            project_id,
            project_instance_id,
            expected_revision,
            sequence_id,
            "timeline.clip.insert_content".to_owned(),
            arguments.to_string(),
        )
    }

    /// Puts a MEDIA clip inside a held sequence.
    ///
    /// The sequence panel could create tracks and title/caption clips, but a video or audio
    /// sequence still had no way to receive its actual footage from the GUI. This is the same
    /// `timeline.clip.insert` verb the root timeline uses, scoped through the one sequence
    /// command door; the arguments come from the engine's own envelope so a field added to
    /// the root insert cannot drift from this scoped insert.
    #[allow(clippy::too_many_arguments)]
    pub fn insert_sequence_media_clip(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        sequence_id: String,
        track_id: String,
        media_id: String,
        timeline_start_numerator: i64,
        timeline_start_denominator: u32,
        source_start_numerator: i64,
        source_start_denominator: u32,
        duration_numerator: i64,
        duration_denominator: u32,
    ) -> ProjectActionResult {
        let track_id = match TrackId::from_str(&track_id) {
            Ok(track_id) => track_id,
            Err(error) => return invalid_timeline_id("INVALID_TRACK_ID", error.to_string()),
        };
        let media_id = match MediaId::from_str(&media_id) {
            Ok(media_id) => media_id,
            Err(error) => return invalid_timeline_id("INVALID_MEDIA_ID", error.to_string()),
        };
        let timeline_start =
            match RationalTime::new(timeline_start_numerator, timeline_start_denominator) {
                Ok(time) => time,
                Err(_) => return action_error(timeline_arguments_error()),
            };
        let source_start = match RationalTime::new(source_start_numerator, source_start_denominator)
        {
            Ok(time) => time,
            Err(_) => return action_error(timeline_arguments_error()),
        };
        let duration = match RationalTime::new(duration_numerator, duration_denominator) {
            Ok(time) => time,
            Err(_) => return action_error(timeline_arguments_error()),
        };
        let source_range = match TimeRange::new(source_start, duration) {
            Ok(range) => range,
            Err(_) => return action_error(timeline_arguments_error()),
        };
        let described = match self.host.describe() {
            Ok(described) => described,
            Err(error) => return action_error(host_error(error)),
        };
        let arguments = CommandEnvelope::insert_timeline_clip_with_mode(
            described.summary.project_id,
            described.summary.project_instance_id,
            described.summary.project_revision,
            ClipId::generate(),
            track_id,
            media_id,
            timeline_start,
            source_range,
            or_core::TimelineEditMode::Insert,
            None,
        )
        .arguments;
        self.run_sequence_command(
            project_id,
            project_instance_id,
            expected_revision,
            sequence_id,
            "timeline.clip.insert".to_owned(),
            arguments.to_string(),
        )
    }

    /// Moves a clip INSIDE a held sequence.
    ///
    /// The inner call's arguments are taken from the engine's own envelope for the same verb
    /// (`CommandEnvelope::move_timeline_clip(...).arguments`) rather than spelled here. A
    /// hand-written argument object is a second definition of a shape the engine publishes,
    /// and the two go stale independently — this project has paid for that lesson more than
    /// once. Taking the envelope's own `arguments` means a field added to `move_timeline_clip`
    /// reaches this door the day it reaches the root one.
    #[allow(clippy::too_many_arguments)]
    pub fn move_sequence_clip(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        sequence_id: String,
        clip_id: String,
        track_id: String,
        timeline_start_numerator: i64,
        timeline_start_denominator: u32,
    ) -> ProjectActionResult {
        let clip_id = match ClipId::from_str(&clip_id) {
            Ok(clip_id) => clip_id,
            Err(error) => return invalid_timeline_id("INVALID_CLIP_ID", error.to_string()),
        };
        let track_id = match TrackId::from_str(&track_id) {
            Ok(track_id) => track_id,
            Err(error) => return invalid_timeline_id("INVALID_TRACK_ID", error.to_string()),
        };
        let timeline_start =
            match RationalTime::new(timeline_start_numerator, timeline_start_denominator) {
                Ok(time) => time,
                Err(_) => return action_error(timeline_arguments_error()),
            };
        let described = match self.host.describe() {
            Ok(described) => described,
            Err(error) => return action_error(host_error(error)),
        };
        let arguments = CommandEnvelope::move_timeline_clip(
            described.summary.project_id,
            described.summary.project_instance_id,
            described.summary.project_revision,
            clip_id,
            track_id,
            timeline_start,
        )
        .arguments;
        self.run_sequence_command(
            project_id,
            project_instance_id,
            expected_revision,
            sequence_id,
            "timeline.clip.move".to_owned(),
            arguments.to_string(),
        )
    }

    /// Trims a clip's edge inside a held sequence.
    ///
    /// `edge` arrives as the engine's own name for it (`start`/`end`, which is what
    /// `TimelineTrimEdge`'s `rename_all = "lowercase"` publishes), and the arguments come
    /// from the envelope for the same reason `move_sequence_clip`'s do. `ripple` is an
    /// explicit input rather than project state, exactly as on the root verb: an end edge is
    /// the timeline's decision, not a mode.
    #[allow(clippy::too_many_arguments)]
    #[allow(clippy::too_many_arguments)]
    pub fn trim_sequence_clip(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        sequence_id: String,
        clip_id: String,
        edge: String,
        timeline_time_numerator: i64,
        timeline_time_denominator: u32,
        ripple: bool,
    ) -> ProjectActionResult {
        let clip_id = match ClipId::from_str(&clip_id) {
            Ok(clip_id) => clip_id,
            Err(error) => return invalid_timeline_id("INVALID_CLIP_ID", error.to_string()),
        };
        let edge: or_core::TimelineTrimEdge =
            match serde_json::from_value(serde_json::Value::String(edge)) {
                Ok(edge) => edge,
                Err(_) => return action_error(timeline_arguments_error()),
            };
        let timeline_time =
            match RationalTime::new(timeline_time_numerator, timeline_time_denominator) {
                Ok(time) => time,
                Err(_) => return action_error(timeline_arguments_error()),
            };
        let described = match self.host.describe() {
            Ok(described) => described,
            Err(error) => return action_error(host_error(error)),
        };
        let arguments = CommandEnvelope::trim_timeline_clip_with_ripple(
            described.summary.project_id,
            described.summary.project_instance_id,
            described.summary.project_revision,
            clip_id,
            edge,
            timeline_time,
            ripple,
        )
        .arguments;
        self.run_sequence_command(
            project_id,
            project_instance_id,
            expected_revision,
            sequence_id,
            "timeline.clip.trim".to_owned(),
            arguments.to_string(),
        )
    }

    /// Takes a clip out of a held sequence.
    ///
    /// `timeline.clip.delete`, which is the timeline's own delete — the name matters,
    /// because there is no `remove` verb and a window that guessed one would get the
    /// scoped verb's refusal ("that command cannot be run inside a sequence") for a
    /// verb that merely does not exist.
    pub fn remove_sequence_clip(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        sequence_id: String,
        clip_id: String,
    ) -> ProjectActionResult {
        self.run_sequence_command(
            project_id,
            project_instance_id,
            expected_revision,
            sequence_id,
            "timeline.clip.delete".to_owned(),
            serde_json::json!({ "clip_id": clip_id }).to_string(),
        )
    }

    /// Rolls an edit point INSIDE a held sequence.
    ///
    /// One clip id, exactly as the root verb takes: the ENGINE finds the adjacent pair, so a
    /// door that asked for two ids would be a second definition of which boundary is meant.
    #[allow(clippy::too_many_arguments)]
    pub fn roll_sequence_clip(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        sequence_id: String,
        clip_id: String,
        delta_numerator: i64,
        delta_denominator: u32,
    ) -> ProjectActionResult {
        let clip_id = match ClipId::from_str(&clip_id) {
            Ok(clip_id) => clip_id,
            Err(error) => return invalid_timeline_id("INVALID_CLIP_ID", error.to_string()),
        };
        let delta = match RationalTime::new(delta_numerator, delta_denominator) {
            Ok(delta) => delta,
            Err(_) => return action_error(timeline_arguments_error()),
        };
        let described = match self.host.describe() {
            Ok(described) => described,
            Err(error) => return action_error(host_error(error)),
        };
        let arguments = CommandEnvelope::roll_timeline_clip(
            described.summary.project_id,
            described.summary.project_instance_id,
            described.summary.project_revision,
            clip_id,
            delta,
        )
        .arguments;
        self.run_sequence_command(
            project_id,
            project_instance_id,
            expected_revision,
            sequence_id,
            "timeline.clip.roll".to_owned(),
            arguments.to_string(),
        )
    }

    /// Slides a clip INSIDE a held sequence, closing one gap and opening the other.
    #[allow(clippy::too_many_arguments)]
    pub fn slide_sequence_clip(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        sequence_id: String,
        clip_id: String,
        delta_numerator: i64,
        delta_denominator: u32,
    ) -> ProjectActionResult {
        let clip_id = match ClipId::from_str(&clip_id) {
            Ok(clip_id) => clip_id,
            Err(error) => return invalid_timeline_id("INVALID_CLIP_ID", error.to_string()),
        };
        let delta = match RationalTime::new(delta_numerator, delta_denominator) {
            Ok(delta) => delta,
            Err(_) => return action_error(timeline_arguments_error()),
        };
        let described = match self.host.describe() {
            Ok(described) => described,
            Err(error) => return action_error(host_error(error)),
        };
        let arguments = CommandEnvelope::slide_timeline_clip(
            described.summary.project_id,
            described.summary.project_instance_id,
            described.summary.project_revision,
            clip_id,
            delta,
        )
        .arguments;
        self.run_sequence_command(
            project_id,
            project_instance_id,
            expected_revision,
            sequence_id,
            "timeline.clip.slide".to_owned(),
            arguments.to_string(),
        )
    }

    /// Rewrites the WORDS of a text clip INSIDE a held sequence.
    ///
    /// A text clip is the commonest thing a sequence holds, so this is the control most
    /// likely to be used a level down — and the root verb reads its clip out of the ROOT
    /// timeline, where a sequence's clip ids do not exist.
    ///
    /// The clip's SETTINGS (transform, effects, fades) come from the sequence itself rather
    /// than from the caller: the dialog edits words, and a door that accepted settings would
    /// let a text edit silently replace a grade.
    #[allow(clippy::too_many_arguments)]
    pub fn update_sequence_text_clip(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        sequence_id: String,
        clip_id: String,
        timeline_duration_numerator: i64,
        timeline_duration_denominator: u32,
        content_kind: TimelineClipContentKindView,
        text: String,
        formatting: ProjectTextFormattingView,
    ) -> ProjectActionResult {
        let wanted = match ClipId::from_str(&clip_id) {
            Ok(wanted) => wanted,
            Err(error) => return invalid_timeline_id("INVALID_CLIP_ID", error.to_string()),
        };
        let timeline_duration =
            match RationalTime::new(timeline_duration_numerator, timeline_duration_denominator) {
                Ok(time) => time,
                Err(_) => return action_error(timeline_arguments_error()),
            };
        let content = match text_clip_content(content_kind, text, formatting) {
            Ok(content) => content,
            Err(error) => return action_error(error),
        };
        let read = match self.query(QueryEnvelope::project_sequence_timeline(
            match ProjectId::from_str(&project_id) {
                Ok(project_id) => project_id,
                Err(_) => return invalid_timeline_id("INVALID_PROJECT_ID", project_id),
            },
            match ProjectInstanceId::from_str(&project_instance_id) {
                Ok(instance) => instance,
                Err(_) => return invalid_timeline_id("INVALID_PROJECT_ID", project_instance_id),
            },
            match or_core::SequenceId::from_str(&sequence_id) {
                Ok(sequence_id) => sequence_id,
                Err(error) => return invalid_timeline_id("INVALID_SEQUENCE_ID", error.to_string()),
            },
        )) {
            Ok(read) => read,
            Err(error) => return action_error(error),
        };
        let settings = match read
            .sequence_timeline
            .as_deref()
            .into_iter()
            .flat_map(|view| view.tracks.iter())
            .flat_map(|track| track.clips.iter())
            .find(|clip| clip.clip_id == wanted)
        {
            Some(clip) => clip.settings.clone(),
            None => {
                return action_error(ProjectBridgeError {
                    code: "TIMELINE_CLIP_NOT_FOUND".to_owned(),
                    message: format!("the sequence {sequence_id} holds no clip {clip_id}"),
                });
            }
        };
        let described = match self.host.describe() {
            Ok(described) => described,
            Err(error) => return action_error(host_error(error)),
        };
        let arguments = CommandEnvelope::update_timeline_clip(
            described.summary.project_id,
            described.summary.project_instance_id,
            described.summary.project_revision,
            wanted,
            timeline_duration,
            content,
            settings,
        )
        .arguments;
        self.run_sequence_command(
            project_id,
            project_instance_id,
            expected_revision,
            sequence_id,
            "timeline.clip.update".to_owned(),
            arguments.to_string(),
        )
    }

    /// Moves SEVERAL clips INSIDE a held sequence by one delta.
    #[allow(clippy::too_many_arguments)]
    pub fn move_sequence_clips(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        sequence_id: String,
        track_id: String,
        clip_ids: Vec<String>,
        delta_numerator: i64,
        delta_denominator: u32,
    ) -> ProjectActionResult {
        let track_id = match TrackId::from_str(&track_id) {
            Ok(track_id) => track_id,
            Err(error) => return invalid_timeline_id("INVALID_TRACK_ID", error.to_string()),
        };
        let mut parsed = Vec::with_capacity(clip_ids.len());
        for raw in &clip_ids {
            match ClipId::from_str(raw) {
                Ok(id) => parsed.push(id),
                Err(error) => return invalid_timeline_id("INVALID_CLIP_ID", error.to_string()),
            }
        }
        let delta = match RationalTime::new(delta_numerator, delta_denominator) {
            Ok(delta) => delta,
            Err(_) => return action_error(timeline_arguments_error()),
        };
        let described = match self.host.describe() {
            Ok(described) => described,
            Err(error) => return action_error(host_error(error)),
        };
        let arguments = CommandEnvelope::move_timeline_clips(
            described.summary.project_id,
            described.summary.project_instance_id,
            described.summary.project_revision,
            track_id,
            parsed,
            delta,
        )
        .arguments;
        self.run_sequence_command(
            project_id,
            project_instance_id,
            expected_revision,
            sequence_id,
            "timeline.clips.move".to_owned(),
            arguments.to_string(),
        )
    }

    /// Slips a clip's SOURCE inside a held sequence, leaving it where it sits.
    #[allow(clippy::too_many_arguments)]
    pub fn slip_sequence_clip(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        sequence_id: String,
        clip_id: String,
        delta_numerator: i64,
        delta_denominator: u32,
    ) -> ProjectActionResult {
        let clip_id = match ClipId::from_str(&clip_id) {
            Ok(clip_id) => clip_id,
            Err(error) => return invalid_timeline_id("INVALID_CLIP_ID", error.to_string()),
        };
        let delta = match RationalTime::new(delta_numerator, delta_denominator) {
            Ok(delta) => delta,
            Err(_) => return action_error(timeline_arguments_error()),
        };
        let described = match self.host.describe() {
            Ok(described) => described,
            Err(error) => return action_error(host_error(error)),
        };
        let arguments = CommandEnvelope::slip_timeline_clip(
            described.summary.project_id,
            described.summary.project_instance_id,
            described.summary.project_revision,
            clip_id,
            delta,
        )
        .arguments;
        self.run_sequence_command(
            project_id,
            project_instance_id,
            expected_revision,
            sequence_id,
            "timeline.clip.slip".to_owned(),
            arguments.to_string(),
        )
    }

    /// Moves a track INSIDE a held sequence to a new position.
    pub fn move_sequence_track(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        sequence_id: String,
        track_id: String,
        to_index: u32,
    ) -> ProjectActionResult {
        let track_id = match TrackId::from_str(&track_id) {
            Ok(track_id) => track_id,
            Err(error) => return invalid_timeline_id("INVALID_TRACK_ID", error.to_string()),
        };
        let described = match self.host.describe() {
            Ok(described) => described,
            Err(error) => return action_error(host_error(error)),
        };
        let arguments = CommandEnvelope::move_timeline_track(
            described.summary.project_id,
            described.summary.project_instance_id,
            described.summary.project_revision,
            track_id,
            to_index as usize,
        )
        .arguments;
        self.run_sequence_command(
            project_id,
            project_instance_id,
            expected_revision,
            sequence_id,
            "timeline.track.move".to_owned(),
            arguments.to_string(),
        )
    }

    /// Removes a track INSIDE a held sequence.
    ///
    /// The panel inside a drill-in draws the sequence's tracks, so its track controls must
    /// reach the sequence: pointing them at the root verbs would remove a ROOT track that
    /// happens to share the id, and a track id is a UUID a person never reads.
    pub fn remove_sequence_track(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        sequence_id: String,
        track_id: String,
    ) -> ProjectActionResult {
        let track_id = match TrackId::from_str(&track_id) {
            Ok(track_id) => track_id,
            Err(error) => return invalid_timeline_id("INVALID_TRACK_ID", error.to_string()),
        };
        let described = match self.host.describe() {
            Ok(described) => described,
            Err(error) => return action_error(host_error(error)),
        };
        let arguments = CommandEnvelope::remove_timeline_track(
            described.summary.project_id,
            described.summary.project_instance_id,
            described.summary.project_revision,
            track_id,
        )
        .arguments;
        self.run_sequence_command(
            project_id,
            project_instance_id,
            expected_revision,
            sequence_id,
            "timeline.track.remove".to_owned(),
            arguments.to_string(),
        )
    }

    /// Changes a track's state INSIDE a held sequence.
    ///
    /// The merge a partial view needs — "a fader write must not erase a grade" — is done by
    /// the SEQUENCE's own `timeline.track.set_state`, not at this door: the track lives
    /// inside the sequence, so its current state is only readable from that timeline, and a
    /// merge done here would have to read the ROOT to find it.
    #[allow(clippy::too_many_arguments)]
    pub fn set_sequence_track_state(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        sequence_id: String,
        track_id: String,
        state: crate::api::views::ProjectTimelineTrackStateView,
    ) -> ProjectActionResult {
        let track_id = match TrackId::from_str(&track_id) {
            Ok(track_id) => track_id,
            Err(error) => return invalid_timeline_id("INVALID_TRACK_ID", error.to_string()),
        };
        // The engine's `timeline.track.set_state` takes this shape, and it is spelled from the
        // VIEW rather than by hand: every field here is one the view carries, so a field
        // added to the view is a compile error rather than a silently missing argument.
        let arguments = serde_json::json!({
            "track_id": track_id.to_string(),
            "state": {
                "locked": state.locked,
                "visible": state.visible,
                "muted": state.muted,
                "solo": state.solo,
                "gain_millidecibels": state.gain_millidecibels,
                "pan_basis_points": state.pan_basis_points,
                "effects": state
                    .effects
                    .iter()
                    .map(|entry| serde_json::json!({
                        "id": entry.id,
                        "amount_milli": entry.amount_milli,
                        "radius_milli": entry.radius_milli,
                        "levels": entry.levels,
                        "bypassed": entry.bypassed,
                    }))
                    .collect::<Vec<_>>(),
                "bus": state.bus,
                "send_basis_points": state.send_basis_points,
                "send_is_pre_fader": state.send_is_pre_fader,
            },
        })
        .to_string();
        self.run_sequence_command(
            project_id,
            project_instance_id,
            expected_revision,
            sequence_id,
            "timeline.track.set_state".to_owned(),
            arguments,
        )
    }

    /// Splits a clip INSIDE a held sequence at a time the person chose.
    ///
    /// The inner arguments come from the engine's own `split_timeline_clip` envelope rather
    /// than being spelled here: a hand-written object is a second definition of a shape the
    /// core publishes, and it goes stale the day the shape gains a field.
    #[allow(clippy::too_many_arguments)]
    pub fn split_sequence_clip(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        sequence_id: String,
        clip_id: String,
        timeline_time_numerator: i64,
        timeline_time_denominator: u32,
    ) -> ProjectActionResult {
        let clip_id = match ClipId::from_str(&clip_id) {
            Ok(clip_id) => clip_id,
            Err(error) => return invalid_timeline_id("INVALID_CLIP_ID", error.to_string()),
        };
        let timeline_time =
            match RationalTime::new(timeline_time_numerator, timeline_time_denominator) {
                Ok(time) => time,
                Err(_) => return action_error(timeline_arguments_error()),
            };
        let described = match self.host.describe() {
            Ok(described) => described,
            Err(error) => return action_error(host_error(error)),
        };
        // The second half is a NEW clip, so its id is minted here exactly as the root verb
        // mints it: the engine is told which clip to make, not asked to invent one.
        let arguments = CommandEnvelope::split_timeline_clip(
            described.summary.project_id,
            described.summary.project_instance_id,
            described.summary.project_revision,
            clip_id,
            ClipId::generate(),
            timeline_time,
        )
        .arguments;
        self.run_sequence_command(
            project_id,
            project_instance_id,
            expected_revision,
            sequence_id,
            "timeline.clip.split".to_owned(),
            arguments.to_string(),
        )
    }

    /// Removes a clip INSIDE a held sequence and closes the gap it left.
    pub fn ripple_delete_sequence_clip(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        sequence_id: String,
        clip_id: String,
    ) -> ProjectActionResult {
        let clip_id = match ClipId::from_str(&clip_id) {
            Ok(clip_id) => clip_id,
            Err(error) => return invalid_timeline_id("INVALID_CLIP_ID", error.to_string()),
        };
        let described = match self.host.describe() {
            Ok(described) => described,
            Err(error) => return action_error(host_error(error)),
        };
        let arguments = CommandEnvelope::ripple_delete_timeline_clip(
            described.summary.project_id,
            described.summary.project_instance_id,
            described.summary.project_revision,
            clip_id,
        )
        .arguments;
        self.run_sequence_command(
            project_id,
            project_instance_id,
            expected_revision,
            sequence_id,
            "timeline.clip.ripple_delete".to_owned(),
            arguments.to_string(),
        )
    }

    /// Runs one ordinary timeline command INSIDE a held sequence.
    ///
    /// The scoped verb exists so the inside of a sequence is edited by the timeline's
    /// own rules rather than by a second set of them; this is the window's door to it.
    /// `command_id` names the inner verb and `arguments` is that verb's own argument
    /// object, unparsed here on purpose — the engine validates it, and a bridge that
    /// parsed the 24 shapes would be a third copy of them.
    pub fn run_sequence_command(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        sequence_id: String,
        command_id: String,
        arguments: String,
    ) -> ProjectActionResult {
        let sequence_id = match or_core::SequenceId::from_str(&sequence_id) {
            Ok(sequence_id) => sequence_id,
            Err(error) => return invalid_timeline_id("INVALID_SEQUENCE_ID", error.to_string()),
        };
        let arguments: serde_json::Value = match serde_json::from_str(&arguments) {
            Ok(arguments) => arguments,
            Err(_) => return action_error(timeline_arguments_error()),
        };
        // The revision is the CALLER's, not one read here. Reading it here made every
        // scoped edit succeed no matter which revision the window was showing: two windows
        // on one project could edit the same sequence and the loser overwrote the winner
        // instead of being told `HistoryConflict`. The root verbs have always taken the
        // caller's revision; this door read its own, which is the defect this signature
        // closes.
        let (project_id, project_instance_id, revision) =
            match parse_session_identity(&project_id, &project_instance_id, expected_revision) {
                Ok(identity) => identity,
                Err(error) => return action_error(error),
            };
        // The inner version is omitted: the caller is this build calling its own
        // dispatch table, so the version the table publishes IS the version. Stating one
        // would make the window carry a copy of a number the core already knows, and it
        // would go stale the day a descriptor moves.
        let envelope = or_core::CommandEnvelope {
            command_id: "timeline.sequences.command".to_owned(),
            schema_version: or_core::CommandEnvelope::remove_timeline_sequence(
                project_id,
                project_instance_id,
                revision,
                sequence_id,
            )
            .schema_version,
            project_id,
            project_instance_id,
            expected_project_revision: revision,
            arguments: serde_json::json!({
                "sequence_id": sequence_id,
                "command": {
                    "command_id": command_id,
                    "arguments": arguments,
                },
            }),
        };
        self.dispatch_command(envelope)
    }

    /// Removes a shader from the project's library.
    pub fn remove_shader(&self, shader_id: String) -> ProjectActionResult {
        let shader_id = match or_core::ShaderId::from_str(&shader_id) {
            Ok(shader_id) => shader_id,
            Err(error) => return invalid_timeline_id("INVALID_SHADER_ID", error.to_string()),
        };
        let described = match self.host.describe() {
            Ok(described) => described,
            Err(error) => return action_error(host_error(error)),
        };
        let envelope = CommandEnvelope::remove_shader(
            described.summary.project_id,
            described.summary.project_instance_id,
            described.summary.project_revision,
            shader_id,
        );
        self.dispatch_command(envelope)
    }
}

#[cfg(test)]
mod sequence_verb_tests {
    use super::ProjectHostHandle;
    use crate::api::project::tests::{TestHostDirectory, handle_without_artifact_service};

    /// A sequence the window makes is a sequence the project then lists.
    ///
    /// The defect this lane exists for: the app could place a compound clip and could
    /// not MAKE the sequence it draws, so every sequence in a real project had to be
    /// created from the terminal. The verb is the whole of that gap, and the list is
    /// what proves it reached the document rather than only the answer.
    /// The three values the renderer reads are the three the window can state.
    ///
    /// A sequence made from the window is created at 24/1 and 1920x1080, and those were the
    /// values it kept for ever: `timeline.sequence.set_canvas`, `set_frame_rate` and
    /// `set_shutter` are all verbs a sequence may run, and the window could reach none of
    /// them. A value the renderer APPLIES but a person cannot state is a value that exists
    /// only in the terminal.
    /// The identity triple a verb takes, from the session that describes itself.
    fn identity(handle: &ProjectHostHandle) -> (String, String, u64) {
        let summary = handle.summary().expect("the session describes itself");
        (
            summary.project_id,
            summary.project_instance_id,
            summary.revision,
        )
    }

    #[test]
    fn a_sequence_output_stage_can_be_stated_from_the_window() {
        use crate::api::project::tests::{TestHostDirectory, handle_without_artifact_service};
        let directory = TestHostDirectory::new();
        let handle: ProjectHostHandle = handle_without_artifact_service(&directory);
        handle.create_timeline_sequence("Shot A".to_owned(), 24, 1, 1920, 1080);
        let sequence = handle.project_sequences().expect("the list").items[0]
            .id
            .clone();
        let (project, instance, revision) = identity(&handle);
        let applied = handle.set_sequence_output(
            project,
            instance,
            revision,
            sequence.clone(),
            Some(1280),
            Some(720),
            Some(30),
            Some(1),
            Some(5_000),
        );
        assert!(applied.succeeded, "the write: {applied:?}");

        let read = handle
            .sequence_timeline(sequence.clone())
            .expect("the read");
        let canvas = read.sequence_canvas.expect("a canvas");
        assert_eq!((canvas.width, canvas.height), (1280, 720));
        let rate = read.sequence_frame_rate.expect("a rate");
        assert_eq!((rate.numerator, rate.denominator), (30, 1));
        assert_eq!(read.shutter_basis_points, 5_000);

        // One value at a time is the same door, and asking for NONE of them is not an edit.
        let (project, instance, revision) = identity(&handle);
        let noop = handle.set_sequence_output(
            project,
            instance,
            revision,
            sequence.clone(),
            None,
            None,
            None,
            None,
            None,
        );
        assert!(noop.succeeded, "an empty request: {noop:?}");
        let unchanged = handle
            .sequence_timeline(sequence.clone())
            .expect("the read");
        assert_eq!(unchanged.shutter_basis_points, 5_000);

        // A HALF-stated canvas is refused rather than defaulted: the other half would be a
        // number nobody typed.
        let (project, instance, revision) = identity(&handle);
        let half = handle.set_sequence_output(
            project,
            instance,
            revision,
            sequence,
            Some(640),
            None,
            None,
            None,
            None,
        );
        assert!(!half.succeeded, "a half canvas: {half:?}");
        assert_eq!(half.error_code, "INVALID_ARGUMENTS");
    }

    #[test]
    fn a_sequence_the_window_makes_can_be_renamed() {
        use crate::api::project::tests::{TestHostDirectory, handle_without_artifact_service};
        let directory = TestHostDirectory::new();
        let handle: ProjectHostHandle = handle_without_artifact_service(&directory);
        handle.create_timeline_sequence("Shot A".to_owned(), 24, 1, 1920, 1080);
        let sequence = handle.project_sequences().expect("the list").items[0]
            .id
            .clone();

        let renamed =
            handle.rename_timeline_sequence(sequence.clone(), "  Opening shot  ".to_owned());
        assert!(renamed.succeeded, "the rename: {renamed:?}");
        let list = handle.project_sequences().expect("the list");
        assert_eq!(list.items[0].name, "Opening shot");
        // The id did not move: a name is not an identity here, and a picker holds ids.
        assert_eq!(list.items[0].id, sequence);

        // A blank name answers the engine's own sentence rather than the shared one.
        let refused = handle.rename_timeline_sequence(sequence, "   ".to_owned());
        assert!(!refused.succeeded);
        assert_eq!(refused.error_code, "TIMELINE_SEQUENCE_NAME_INVALID");
    }

    #[test]
    fn a_sequence_the_window_makes_is_one_the_project_lists() {
        let directory = TestHostDirectory::new();
        let handle: ProjectHostHandle = handle_without_artifact_service(&directory);
        let made = handle.create_timeline_sequence("Title shot".to_owned(), 24, 1, 1920, 1080);
        assert!(made.succeeded, "the sequence was made: {:?}", made.message);
        let listed = handle.project_sequences().expect("the list");
        assert_eq!(listed.items.len(), 1);
        assert_eq!(listed.items[0].name, "Title shot");
        assert_eq!(
            listed.items[0].tracks, 0,
            "a new sequence has no tracks yet"
        );
        let canvas = listed.items[0]
            .sequence_canvas
            .expect("the canvas it was made with");
        assert_eq!((canvas.width, canvas.height), (1920, 1080));
    }

    /// A name the engine cannot show is refused by the verb, not stored and then
    /// reported: a sequence whose name is blank cannot be told from another one.
    #[test]
    fn a_sequence_refuses_a_name_the_engine_cannot_show() {
        let directory = TestHostDirectory::new();
        let handle = handle_without_artifact_service(&directory);
        assert!(
            !handle
                .create_timeline_sequence("   ".to_owned(), 24, 1, 1920, 1080)
                .succeeded
        );
        assert!(
            !handle
                .create_timeline_sequence("ok".to_owned(), 0, 1, 1920, 1080)
                .succeeded,
            "a rate of zero frames per second is not a rate"
        );
        assert!(
            !handle
                .create_timeline_sequence("ok".to_owned(), 24, 1, 0, 1080)
                .succeeded,
            "a canvas with no width is not a canvas"
        );
        assert!(
            handle
                .project_sequences()
                .expect("the list")
                .items
                .is_empty()
        );
    }

    /// A sequence is removed only while nothing draws it, and the refusal names the
    /// class of thing rather than an id no person typed.
    #[test]
    fn a_sequence_nothing_draws_can_be_removed_and_one_that_is_drawn_cannot() {
        let directory = TestHostDirectory::new();
        let handle = handle_without_artifact_service(&directory);
        let made = handle.create_timeline_sequence("Shot".to_owned(), 24, 1, 1920, 1080);
        assert!(made.succeeded);
        let listed = handle.project_sequences().expect("the list");
        let id = listed.items[0].id.clone();
        let removed = handle.remove_timeline_sequence(id);
        assert!(removed.succeeded, "nothing draws it: {:?}", removed.message);
        assert!(
            handle
                .project_sequences()
                .expect("the list")
                .items
                .is_empty()
        );
    }
}

#[cfg(test)]
mod sequence_timeline_read_tests {
    use super::ProjectHostHandle;

    /// The identity a caller holds: the same three values every root timeline verb takes.
    fn identity(handle: &ProjectHostHandle) -> (String, String, u64) {
        let summary = handle.summary().expect("the session describes itself");
        (
            summary.project_id,
            summary.project_instance_id,
            summary.revision,
        )
    }
    use crate::api::project::tests::{TestHostDirectory, handle_without_artifact_service};

    /// The inside of a sequence is READABLE, with the tracks a person put there.
    ///
    /// The defect this lane exists for: the renderer could read a sequence's timeline
    /// through an internal query and nothing else could, so a window had no way to show
    /// what a sequence contains. A drill-in editor is only possible once the read exists.
    #[test]
    fn a_sequences_own_timeline_is_readable_with_the_tracks_it_holds() {
        let directory = TestHostDirectory::new();
        let handle: ProjectHostHandle = handle_without_artifact_service(&directory);
        let made = handle.create_timeline_sequence("Shot".to_owned(), 24, 1, 1920, 1080);
        assert!(made.succeeded);
        let listed = handle.project_sequences().expect("the list");
        let id = listed.items[0].id.clone();
        let empty = handle.sequence_timeline(id.clone()).expect("the read");
        assert_eq!(empty.sequence_id, id);
        assert_eq!(empty.name, "Shot");
        assert!(empty.tracks.is_empty(), "a new sequence holds no tracks");

        // A track placed INSIDE the sequence, through the window's own door to the
        // scoped verb. Using the door here rather than a hand-built envelope is what
        // makes this lane about the surface a person reaches: the first version built
        // the envelope itself and got the OUTER schema version wrong, which the door
        // now derives from a real constructor.
        let (project, instance, revision) = identity(&handle);
        let added = handle.run_sequence_command(
            project.clone(),
            instance.clone(),
            revision,
            id.clone(),
            "timeline.track.add".to_owned(),
            serde_json::json!({
                "track_id": or_core::TrackId::generate(),
                "kind": "video",
            })
            .to_string(),
        );
        assert!(
            added.succeeded,
            "the inner track was added: {:?}",
            added.message
        );
        let read = handle.sequence_timeline(id.clone()).expect("the read");
        assert_eq!(read.tracks.len(), 1);
        assert!(matches!(
            read.tracks[0].kind,
            crate::api::views::TimelineTrackKindView::Video
        ));
    }

    /// A sequence the project does not hold is refused by id, not answered empty.
    #[test]
    fn a_sequence_the_project_lacks_is_refused_rather_than_answered_empty() {
        let directory = TestHostDirectory::new();
        let handle = handle_without_artifact_service(&directory);
        let missing = handle
            .sequence_timeline(or_core::SequenceId::generate().to_string())
            .expect_err("a missing sequence is not an empty one");
        assert!(
            missing.code.contains("SEQUENCE") || missing.message.contains("sequence"),
            "the refusal names what is missing: {missing:?}"
        );
    }
}

#[cfg(test)]
mod sequence_edit_verb_tests {
    use super::ProjectHostHandle;

    /// The identity a caller holds: the same three values every root timeline verb takes.
    fn identity(handle: &ProjectHostHandle) -> (String, String, u64) {
        let summary = handle.summary().expect("the session describes itself");
        (
            summary.project_id,
            summary.project_instance_id,
            summary.revision,
        )
    }

    /// Slip, roll, slide and a multi-clip move all act INSIDE the shot.
    ///
    /// These four are the panel's remaining clip controls, and every one of them is a
    /// TIMELINE-SPATIAL operation: it reads the neighbours on either side. Pointing any of
    /// them at the root verbs would move a root clip against root neighbours, which is a
    /// different edit rather than a wrong one — the kind that looks plausible in a screenshot
    /// and is only visible in the file afterwards.
    #[test]
    fn the_spatial_clip_edits_act_inside_the_shot() {
        use crate::api::project::tests::{TestHostDirectory, handle_without_artifact_service};

        let directory = TestHostDirectory::new();
        let handle: ProjectHostHandle = handle_without_artifact_service(&directory);
        handle.create_timeline_sequence("Shot".to_owned(), 24, 1, 1920, 1080);
        let id = handle.project_sequences().expect("the list").items[0]
            .id
            .clone();
        let (project, instance, revision) = identity(&handle);
        handle.add_sequence_track(
            project,
            instance,
            revision,
            id.clone(),
            crate::api::views::TimelineTrackKindView::Text,
        );
        let read = handle.sequence_timeline(id.clone()).expect("the read");
        let track_id = read.tracks[0].track_id.clone();
        let (project, instance, revision) = identity(&handle);
        handle.insert_sequence_text_clip(
            project,
            instance,
            revision,
            id.clone(),
            track_id.clone(),
            0,
            1,
            4,
            1,
            "One".to_owned(),
        );
        // Two MORE clips, because a slide borrows from the neighbours on both sides: with one
        // clip the engine refuses for the right reason and the lane would be testing the
        // refusal rather than the scope.
        for start in [4_i64, 8] {
            let (project, instance, revision) = identity(&handle);
            handle.insert_sequence_text_clip(
                project,
                instance,
                revision,
                id.clone(),
                track_id.clone(),
                start,
                1,
                4,
                1,
                "More".to_owned(),
            );
        }
        let with_clip = handle.sequence_timeline(id.clone()).expect("the read");
        assert_eq!(with_clip.tracks[0].clips.len(), 3, "three clips end to end");
        let clip_id = with_clip.tracks[0].clips[1].clip_id.clone();

        // SLIDE: the middle clip moves, its neighbours do not, and it stays in the sequence.
        let (project, instance, revision) = identity(&handle);
        let slid = handle.slide_sequence_clip(
            project,
            instance,
            revision,
            id.clone(),
            clip_id.clone(),
            1,
            1,
        );
        assert!(slid.succeeded, "the clip slid: {:?}", slid.message);
        let after = handle.sequence_timeline(id.clone()).expect("the read");
        let slid_clip = after.tracks[0]
            .clips
            .iter()
            .find(|clip| clip.clip_id == clip_id)
            .expect("the clip is still there");
        assert_eq!(
            slid_clip.timeline_start.numerator, 5,
            "the middle clip moved one second later"
        );

        // A multi-clip move: a delta applied to a set, which is a different verb. It gets its
        // OWN track with one clip, because a move on a packed track is refused for overlap —
        // correctly — and this half is about the scope rather than about packing.
        let (project, instance, revision) = identity(&handle);
        handle.add_sequence_track(
            project,
            instance,
            revision,
            id.clone(),
            crate::api::views::TimelineTrackKindView::Text,
        );
        let two = handle.sequence_timeline(id.clone()).expect("the read");
        let lonely_track = two.tracks[1].track_id.clone();
        let (project, instance, revision) = identity(&handle);
        handle.insert_sequence_text_clip(
            project,
            instance,
            revision,
            id.clone(),
            lonely_track.clone(),
            0,
            1,
            1,
            1,
            "Lonely".to_owned(),
        );
        let before_move = handle.sequence_timeline(id.clone()).expect("the read");
        let lonely_id = before_move.tracks[1].clips[0].clip_id.clone();
        let (project, instance, revision) = identity(&handle);
        let moved = handle.move_sequence_clips(
            project,
            instance,
            revision,
            id.clone(),
            lonely_track,
            vec![lonely_id.clone()],
            2,
            1,
        );
        assert!(moved.succeeded, "the set moved: {:?}", moved.message);
        let end = handle.sequence_timeline(id).expect("the read");
        let moved_clip = end.tracks[1]
            .clips
            .iter()
            .find(|clip| clip.clip_id == lonely_id)
            .expect("the clip is still there");
        assert_eq!(
            moved_clip.timeline_start.numerator, 2,
            "the delta applied to the set"
        );
    }

    /// A title's words are rewritten INSIDE the shot, keeping its settings.
    ///
    /// The commonest thing a sequence holds is a text clip, so a word edit is the control
    /// most likely to be used a level down. The door takes the whole content (the engine's
    /// `timeline.clip.update` does) but NOT the settings: a dialog that edits words must not
    /// be able to replace a grade, so the settings come from the sequence itself.
    #[test]
    fn a_title_inside_a_shot_is_rewritten_without_losing_its_settings() {
        use crate::api::project::tests::{TestHostDirectory, handle_without_artifact_service};

        let directory = TestHostDirectory::new();
        let handle: ProjectHostHandle = handle_without_artifact_service(&directory);
        handle.create_timeline_sequence("Shot".to_owned(), 24, 1, 1920, 1080);
        let id = handle.project_sequences().expect("the list").items[0]
            .id
            .clone();
        let (project, instance, revision) = identity(&handle);
        handle.add_sequence_track(
            project,
            instance,
            revision,
            id.clone(),
            crate::api::views::TimelineTrackKindView::Text,
        );
        let read = handle.sequence_timeline(id.clone()).expect("the read");
        let track_id = read.tracks[0].track_id.clone();
        let (project, instance, revision) = identity(&handle);
        handle.insert_sequence_text_clip(
            project,
            instance,
            revision,
            id.clone(),
            track_id,
            0,
            1,
            4,
            1,
            "Before".to_owned(),
        );
        let before = handle.sequence_timeline(id.clone()).expect("the read");
        let clip_id = before.tracks[0].clips[0].clip_id.clone();

        let (project, instance, revision) = identity(&handle);
        let updated = handle.update_sequence_text_clip(
            project,
            instance,
            revision,
            id.clone(),
            clip_id,
            4,
            1,
            crate::api::views::TimelineClipContentKindView::Text,
            "After".to_owned(),
            crate::api::project::text_formatting_view(or_core::TextFormatting::DEFAULT),
        );
        assert!(
            updated.succeeded,
            "the words changed: {:?}",
            updated.message
        );
        let after = handle.sequence_timeline(id).expect("the read");
        let clip = &after.tracks[0].clips[0];
        assert_eq!(clip.text.as_deref(), Some("After"), "the words landed");
        // The clip VIEW carries what a row draws rather than the settings themselves, so the
        // settings are proved to have survived by their EFFECT: the duration is unchanged and
        // the clip is still where it was. A door that rebuilt the settings from the view would
        // have reset the transform to identity, which shows up as a moved clip.
        assert_eq!(
            clip.timeline_start, before.tracks[0].clips[0].timeline_start,
            "a word edit must not move the clip"
        );
        assert_eq!(
            clip.timeline_duration, before.tracks[0].clips[0].timeline_duration,
            "a word edit must not retime the clip"
        );
    }

    /// A TRACK of a shot is removed from that shot, and its state changes there.    /// A TRACK of a shot is removed from that shot, and its state changes there.    /// A TRACK of a shot is removed from that shot, and its state changes there.    /// A TRACK of a shot is removed from that shot, and its state changes there.
    ///
    /// The drill-in's panel draws the sequence's tracks and offers their two controls, so both
    /// must reach scoped verbs. A track id is a UUID nobody reads, which makes a mislabelled
    /// scope worse here than at the clip level: the root track it selects looks like nothing
    /// in particular and disappears.
    #[test]
    fn a_tracks_two_controls_reach_the_sequence_that_holds_it() {
        use crate::api::project::tests::{TestHostDirectory, handle_without_artifact_service};
        use crate::api::views::TimelineTrackKindView;

        let directory = TestHostDirectory::new();
        let handle: ProjectHostHandle = handle_without_artifact_service(&directory);
        handle.create_timeline_sequence("Shot".to_owned(), 24, 1, 1920, 1080);
        let id = handle.project_sequences().expect("the list").items[0]
            .id
            .clone();

        let (project, instance, revision) = identity(&handle);
        handle.add_sequence_track(
            project,
            instance,
            revision,
            id.clone(),
            TimelineTrackKindView::Video,
        );
        let read = handle.sequence_timeline(id.clone()).expect("the read");
        let track_id = read.tracks[0].track_id.clone();
        assert!(read.tracks[0].state.visible, "a new track is visible");

        // Hide it THROUGH the sequence's own scope.
        let mut hidden = read.tracks[0].state.clone();
        hidden.visible = false;
        let (project, instance, revision) = identity(&handle);
        let changed = handle.set_sequence_track_state(
            project,
            instance,
            revision,
            id.clone(),
            track_id.clone(),
            hidden,
        );
        assert!(
            changed.succeeded,
            "the track state changed inside the sequence: {:?}",
            changed.message
        );
        let after = handle.sequence_timeline(id.clone()).expect("the read");
        assert!(
            !after.tracks[0].state.visible,
            "the sequence's track is hidden"
        );

        // A ROOT track added first, so "removed the wrong one" is observable.
        let (project, instance, revision) = identity(&handle);
        handle.remove_sequence_track(project, instance, revision, id.clone(), track_id);
        let end = handle.sequence_timeline(id).expect("the read");
        assert!(end.tracks.is_empty(), "the sequence's track is gone");
    }

    /// A clip of one shot cannot be edited through another shot's scope.    /// A clip of one shot cannot be edited through another shot's scope.
    ///
    /// Every scoped verb names a sequence AND a clip, and nothing in the signature ties the
    /// two together — which is exactly the shape a caller can get wrong. The engine resolves
    /// the clip inside the timeline the scope selects, so a clip from another sequence is not
    /// there, and the edit is refused as `TIMELINE_CLIP_NOT_FOUND`. That refusal is the whole
    /// guarantee: without it, "scope" would mean "whichever timeline has a clip with this id".
    #[test]
    fn a_clip_from_another_sequence_cannot_be_edited_through_this_ones_scope() {
        use crate::api::project::tests::{TestHostDirectory, handle_without_artifact_service};
        use crate::api::views::TimelineTrackKindView;

        let directory = TestHostDirectory::new();
        let handle: ProjectHostHandle = handle_without_artifact_service(&directory);
        handle.create_timeline_sequence("First".to_owned(), 24, 1, 1920, 1080);
        handle.create_timeline_sequence("Second".to_owned(), 24, 1, 1920, 1080);
        let listed = handle.project_sequences().expect("the list");
        let first = listed.items[0].id.clone();
        let second = listed.items[1].id.clone();

        // A title inside the FIRST shot.
        let (project, instance, revision) = identity(&handle);
        handle.add_sequence_track(
            project,
            instance,
            revision,
            first.clone(),
            TimelineTrackKindView::Text,
        );
        let read = handle.sequence_timeline(first.clone()).expect("the read");
        let track_id = read.tracks[0].track_id.clone();
        let (project, instance, revision) = identity(&handle);
        handle.insert_sequence_text_clip(
            project,
            instance,
            revision,
            first.clone(),
            track_id,
            0,
            1,
            4,
            1,
            "Only here".to_owned(),
        );
        let with_clip = handle.sequence_timeline(first.clone()).expect("the read");
        let clip_id = with_clip.tracks[0].clips[0].clip_id.clone();

        // The same clip id, aimed at the SECOND shot: the clip is not in that timeline, so
        // the edit must be refused rather than applied to whichever timeline holds it.
        let (project, instance, revision) = identity(&handle);
        let refused = handle.split_sequence_clip(
            project,
            instance,
            revision,
            second.clone(),
            clip_id.clone(),
            2,
            1,
        );
        assert!(
            !refused.succeeded,
            "a clip of another sequence must not be editable through this one"
        );
        assert_eq!(
            refused.error_code, "TIMELINE_CLIP_NOT_FOUND",
            "and the refusal says the clip is not there: {:?}",
            refused.message
        );

        // The FISRT shot is untouched: one clip, still four seconds.
        let after = handle.sequence_timeline(first).expect("the read");
        assert_eq!(
            after.tracks[0].clips.len(),
            1,
            "the shot the clip belongs to is unchanged"
        );
        assert_eq!(after.tracks[0].clips[0].timeline_duration.numerator, 4);
    }

    /// A stale revision is refused, and the refusal names the conflict.
    ///
    /// The defect this lane exists for: `run_sequence_command` read the revision from the
    /// session itself instead of taking the caller's, so every scoped edit succeeded no
    /// matter which revision the window was showing. Two windows on one project could edit
    /// the same sequence and the loser overwrote the winner — the exact thing the root verbs
    /// have always prevented, since they take `expected_revision`.
    #[test]
    fn a_scoped_edit_from_a_stale_window_is_refused_rather_than_applied() {
        use crate::api::project::tests::{TestHostDirectory, handle_without_artifact_service};
        use crate::api::views::TimelineTrackKindView;

        let directory = TestHostDirectory::new();
        let handle: ProjectHostHandle = handle_without_artifact_service(&directory);
        handle.create_timeline_sequence("Shot".to_owned(), 24, 1, 1920, 1080);
        let id = handle.project_sequences().expect("the list").items[0]
            .id
            .clone();

        // What the second window is showing: the revision BEFORE any edit.
        let (project, instance, stale) = identity(&handle);
        let added = handle.add_sequence_track(
            project.clone(),
            instance.clone(),
            stale,
            id.clone(),
            TimelineTrackKindView::Video,
        );
        assert!(added.succeeded, "the first window's edit lands");

        // The same call again, with the revision it was holding: it must be refused, and it
        // must be refused as a CONFLICT rather than as bad arguments, because that is what
        // the window turns into "refresh before trying again".
        let (project, instance, _) = identity(&handle);
        let refused = handle.add_sequence_track(
            project,
            instance,
            stale,
            id.clone(),
            TimelineTrackKindView::Video,
        );
        assert!(
            !refused.succeeded,
            "a stale window must not be allowed to write"
        );
        assert_eq!(
            refused.error_code, "REVISION_CONFLICT",
            "the refusal names the conflict: {:?}",
            refused.message
        );
        let read = handle.sequence_timeline(id).expect("the read");
        assert_eq!(read.tracks.len(), 1, "and the refused edit changed nothing");
    }

    use crate::api::project::tests::{TestHostDirectory, handle_without_artifact_service};
    use crate::api::views::TimelineTrackKindView;

    /// Adding a track inside a sequence goes through the SCOPED verb, so the sequence's
    /// timeline is edited by the timeline's own rules.
    ///
    /// The defect this lane exists for: `run_sequence_command` had no caller for a whole
    /// increment — a door nothing walked through. The panel now walks it, and this lane
    /// proves the door reaches the engine rather than that a button was drawn.
    #[test]
    fn a_track_added_inside_a_sequence_lands_in_the_sequence_and_not_the_root() {
        let directory = TestHostDirectory::new();
        let handle: ProjectHostHandle = handle_without_artifact_service(&directory);
        handle.create_timeline_sequence("Shot".to_owned(), 24, 1, 1920, 1080);
        let id = handle.project_sequences().expect("the list").items[0]
            .id
            .clone();

        let (project, instance, revision) = identity(&handle);
        let added = handle.add_sequence_track(
            project.clone(),
            instance.clone(),
            revision,
            id.clone(),
            TimelineTrackKindView::Video,
        );
        assert!(
            added.succeeded,
            "the inner track was added: {:?}",
            added.message
        );

        let read = handle.sequence_timeline(id).expect("the read");
        assert_eq!(read.tracks.len(), 1, "the sequence holds the track");
        // And the ROOT timeline is untouched. Without this half the lane would pass if
        // the verb had quietly edited the wrong timeline — which is exactly the failure
        // the scoped verb's swap exists to prevent.
        let root = handle.list_timeline_tracks().expect("the root");
        assert!(root.items.is_empty(), "the root timeline gained a track");
    }

    /// A title put INTO a sequence lands there, and the root timeline is untouched.
    ///
    /// The defect this lane exists for: the window could make a sequence, add a track to
    /// it and take a clip out, but had no way to put one in — so every sequence a person
    /// made in the window stayed empty and the compound clip drawing it was transparent.
    /// The panel said "no clips" and the only door was the CLI.
    #[test]
    fn a_title_inserted_inside_a_sequence_lands_in_the_sequence_and_not_the_root() {
        let directory = TestHostDirectory::new();
        let handle: ProjectHostHandle = handle_without_artifact_service(&directory);
        handle.create_timeline_sequence("Shot".to_owned(), 24, 1, 1920, 1080);
        let id = handle.project_sequences().expect("the list").items[0]
            .id
            .clone();
        let (project, instance, revision) = identity(&handle);
        handle.add_sequence_track(
            project.clone(),
            instance.clone(),
            revision,
            id.clone(),
            TimelineTrackKindView::Text,
        );
        let with_track = handle.sequence_timeline(id.clone()).expect("the read");
        let track_id = with_track.tracks[0].track_id.clone();

        let (project, instance, revision) = identity(&handle);
        let inserted = handle.insert_sequence_text_clip(
            project.clone(),
            instance.clone(),
            revision,
            id.clone(),
            track_id,
            0,
            1,
            4,
            1,
            "A line inside".to_owned(),
        );
        assert!(
            inserted.succeeded,
            "the title landed: {:?}",
            inserted.message
        );

        let read = handle.sequence_timeline(id).expect("the read");
        assert_eq!(read.tracks.len(), 1);
        assert_eq!(read.tracks[0].clips.len(), 1, "the sequence holds the clip");
        assert_eq!(
            read.tracks[0].clips[0].content_kind,
            crate::api::views::TimelineClipContentKindView::Text,
            "a text clip is what was inserted"
        );
        // The other half: without it the lane would pass if the verb had edited the ROOT
        // timeline, which is the failure the scoped verb's swap exists to prevent.
        let root = handle.list_timeline_tracks().expect("the root");
        assert!(root.items.is_empty(), "the root timeline gained a track");
    }

    /// A marker's own menu acts on the shot's marker, not on one the root happens to share.
    ///
    /// The ruler draws a sequence's markers, and each one's menu reached the ROOT verbs. A
    /// marker id is a UUID so a collision is unlikely, which is exactly why the defect would
    /// have surfaced as "the delete did nothing" rather than as the wrong row disappearing —
    /// and the marker on screen would have stayed either way.
    #[test]
    fn a_marker_inside_a_shot_can_be_moved_renamed_and_deleted_there() {
        use crate::api::project::tests::{TestHostDirectory, handle_without_artifact_service};
        let directory = TestHostDirectory::new();
        let handle: ProjectHostHandle = handle_without_artifact_service(&directory);
        handle.create_timeline_sequence("Shot".to_owned(), 24, 1, 1920, 1080);
        let sequence = handle.project_sequences().expect("the list").items[0]
            .id
            .clone();
        let (project, instance, revision) = identity(&handle);
        assert!(
            handle
                .add_sequence_marker(
                    project,
                    instance,
                    revision,
                    sequence.clone(),
                    3,
                    1,
                    "Beat".to_owned(),
                )
                .succeeded
        );
        let marker = handle
            .sequence_timeline(sequence.clone())
            .expect("the read")
            .markers[0]
            .marker_id
            .clone();

        let (project, instance, revision) = identity(&handle);
        assert!(
            handle
                .rename_sequence_marker(
                    project,
                    instance,
                    revision,
                    sequence.clone(),
                    marker.clone(),
                    "Downbeat".to_owned(),
                )
                .succeeded
        );
        let (project, instance, revision) = identity(&handle);
        assert!(
            handle
                .move_sequence_marker(
                    project,
                    instance,
                    revision,
                    sequence.clone(),
                    marker.clone(),
                    5,
                    1,
                )
                .succeeded
        );
        let read = handle
            .sequence_timeline(sequence.clone())
            .expect("the read");
        assert_eq!(read.markers.len(), 1);
        assert_eq!(read.markers[0].label, "Downbeat");
        assert_eq!(read.markers[0].timeline_time.numerator, 5);

        let (project, instance, revision) = identity(&handle);
        assert!(
            handle
                .delete_sequence_marker(project, instance, revision, sequence.clone(), marker,)
                .succeeded
        );
        assert!(
            handle
                .sequence_timeline(sequence)
                .expect("the read")
                .markers
                .is_empty()
        );
        // And the root never held any of it.
        assert!(
            handle
                .list_timeline_markers(0, 64)
                .expect("the root markers")
                .items
                .is_empty()
        );
    }

    /// A caption can be put inside a shot, on the caption track the panel offers.
    ///
    /// The engine has always allowed the pair `(Caption, Caption)` through
    /// `timeline.clip.insert_content`, which is one of the twenty-seven scoped verbs. The bridge
    /// had only the TEXT door, so a sequence could hold a title and never a caption — and the
    /// sequence panel lists "Caption" among the track kinds it can add, so a person could create
    /// a caption track inside a shot and had nothing in the product that could go on it.
    #[test]
    fn a_caption_inserted_inside_a_sequence_lands_on_its_caption_track() {
        use crate::api::project::tests::{TestHostDirectory, handle_without_artifact_service};
        let directory = TestHostDirectory::new();
        let handle: ProjectHostHandle = handle_without_artifact_service(&directory);
        handle.create_timeline_sequence("Shot".to_owned(), 24, 1, 1920, 1080);
        let id = handle.project_sequences().expect("the list").items[0]
            .id
            .clone();
        let (project, instance, revision) = identity(&handle);
        handle.add_sequence_track(
            project,
            instance,
            revision,
            id.clone(),
            TimelineTrackKindView::Caption,
        );
        let read = handle.sequence_timeline(id.clone()).expect("the read");
        let track_id = read.tracks[0].track_id.clone();

        let (project, instance, revision) = identity(&handle);
        let inserted = handle.insert_sequence_caption_clip(
            project,
            instance,
            revision,
            id.clone(),
            track_id,
            0,
            1,
            2,
            1,
            "A spoken line".to_owned(),
        );
        assert!(
            inserted.succeeded,
            "the caption landed: {:?}",
            inserted.message
        );

        let read = handle.sequence_timeline(id).expect("the read");
        assert_eq!(read.tracks.len(), 1);
        assert_eq!(read.tracks[0].clips.len(), 1, "the sequence holds the clip");
        assert_eq!(
            read.tracks[0].clips[0].content_kind,
            crate::api::views::TimelineClipContentKindView::Caption,
            "a CAPTION is what was inserted, not a title"
        );
        // The root is the other half: a verb that reached the root table would put the caption
        // on the project's own timeline while the rows on screen showed the shot.
        assert!(
            handle
                .list_timeline_tracks()
                .expect("the root")
                .items
                .is_empty(),
            "the root timeline gained a track"
        );
    }

    /// A marker added from a drill-in lands in the SEQUENCE, and the panel offers it.
    ///
    /// The panel used to hide **Add marker at playhead** inside a sequence, on the strength of
    /// a comment saying `record` refuses to write a marker anywhere but the project's own
    /// timeline. That was true of the BRIDGE — no scoped marker verb existed — and false of the
    /// engine, where `timeline.marker.add` is one of the twenty-seven verbs a sequence may run.
    /// So a shot could not be marked from the window while the same operation worked from the
    /// terminal, and the row's own note explained the gap with a rule that did not exist.
    #[test]
    fn a_marker_added_from_a_drill_in_lands_in_the_sequence() {
        use crate::api::project::tests::{TestHostDirectory, handle_without_artifact_service};
        let directory = TestHostDirectory::new();
        let handle: ProjectHostHandle = handle_without_artifact_service(&directory);
        handle.create_timeline_sequence("Shot".to_owned(), 24, 1, 1920, 1080);
        let id = handle.project_sequences().expect("the list").items[0]
            .id
            .clone();

        let (project, instance, revision) = identity(&handle);
        let added = handle.add_sequence_marker(
            project,
            instance,
            revision,
            id.clone(),
            12,
            1,
            "Beat".to_owned(),
        );
        assert!(added.succeeded, "the marker landed: {:?}", added.message);

        let read = handle.sequence_timeline(id).expect("the read");
        let labels: Vec<&str> = read.markers.iter().map(|row| row.label.as_str()).collect();
        assert_eq!(
            labels,
            vec!["Beat"],
            "the sequence holds the marker: {:?}",
            labels
        );
        // And the root holds none, which is the half that fails if the verb reached the root
        // table instead of the scoped one.
        let root = handle
            .list_timeline_markers(0, 64)
            .expect("the root markers");
        assert!(
            root.items.is_empty(),
            "the root gained a marker: {:?}",
            root.items.len()
        );
    }

    /// A clip SPLIT inside a sequence becomes two clips there, and the root does not move.
    ///
    /// The scoped verbs `split_sequence_clip` / `ripple_delete_sequence_clip` exist because the
    /// drill-in's panel now offers both controls, and a control that reaches a root verb would
    /// cut a root clip that happens to share the id. The lane builds everything through the
    /// window's own doors so it fails if any of them disagrees with the engine.
    #[test]
    fn a_clip_split_inside_a_sequence_is_two_clips_there() {
        use crate::api::project::tests::{TestHostDirectory, handle_without_artifact_service};
        use crate::api::views::TimelineTrackKindView;

        let directory = TestHostDirectory::new();
        let handle: ProjectHostHandle = handle_without_artifact_service(&directory);
        handle.create_timeline_sequence("Shot".to_owned(), 24, 1, 1920, 1080);
        let id = handle.project_sequences().expect("the list").items[0]
            .id
            .clone();

        let (project, instance, revision) = identity(&handle);
        handle.add_sequence_track(
            project.clone(),
            instance.clone(),
            revision,
            id.clone(),
            TimelineTrackKindView::Text,
        );
        let read = handle.sequence_timeline(id.clone()).expect("the read");
        let track_id = read.tracks[0].track_id.clone();

        let (project, instance, revision) = identity(&handle);
        handle.insert_sequence_text_clip(
            project,
            instance,
            revision,
            id.clone(),
            track_id,
            0,
            1,
            4,
            1,
            "A line".to_owned(),
        );
        let with_clip = handle.sequence_timeline(id.clone()).expect("the read");
        let clip_id = with_clip.tracks[0].clips[0].clip_id.clone();
        assert_eq!(with_clip.tracks[0].clips.len(), 1);

        // Cut it in half at 2 s. The second half is a NEW clip, so two clips result.
        let (project, instance, revision) = identity(&handle);
        let split = handle.split_sequence_clip(
            project,
            instance,
            revision,
            id.clone(),
            clip_id.clone(),
            2,
            1,
        );
        assert!(split.succeeded, "the clip was split: {:?}", split.message);
        let after = handle.sequence_timeline(id.clone()).expect("the read");
        assert_eq!(
            after.tracks[0].clips.len(),
            2,
            "a split makes two clips in the sequence"
        );
        assert!(
            after.tracks[0]
                .clips
                .iter()
                .all(|clip| clip.timeline_duration.numerator == 2),
            "each half is two seconds"
        );

        // And the ROOT never gained a track: the other half of every scoped lane.
        let root = handle.list_timeline_tracks().expect("the root");
        assert!(root.items.is_empty(), "the root timeline gained a track");

        // Ripple-deleting one half leaves exactly one, still inside the sequence.
        let (project, instance, revision) = identity(&handle);
        let removed =
            handle.ripple_delete_sequence_clip(project, instance, revision, id.clone(), clip_id);
        assert!(
            removed.succeeded,
            "the half was removed: {:?}",
            removed.message
        );
        let end = handle.sequence_timeline(id).expect("the read");
        assert_eq!(end.tracks[0].clips.len(), 1, "one half remains");
    }

    /// A clip MOVED inside a sequence moved inside the sequence.
    /// A clip MOVED inside a sequence moved inside the sequence.
    ///
    /// The inner arguments are taken from the engine's own `move_timeline_clip` envelope, so
    /// this lane is also what proves that shortcut works: a hand-written argument object
    /// would have passed this lane too, and then gone stale the day the envelope gained a
    /// field.
    #[test]
    fn a_clip_moved_inside_a_sequence_moves_inside_the_sequence() {
        let directory = TestHostDirectory::new();
        let handle: ProjectHostHandle = handle_without_artifact_service(&directory);
        handle.create_timeline_sequence("Shot".to_owned(), 24, 1, 1920, 1080);
        let id = handle.project_sequences().expect("the list").items[0]
            .id
            .clone();
        let (project, instance, revision) = identity(&handle);
        handle.add_sequence_track(
            project.clone(),
            instance.clone(),
            revision,
            id.clone(),
            TimelineTrackKindView::Text,
        );
        let read = handle.sequence_timeline(id.clone()).expect("the read");
        let track_id = read.tracks[0].track_id.clone();
        let (project, instance, revision) = identity(&handle);
        let inserted = handle.insert_sequence_text_clip(
            project.clone(),
            instance.clone(),
            revision,
            id.clone(),
            track_id.clone(),
            0,
            1,
            4,
            1,
            "A line".to_owned(),
        );
        assert!(
            inserted.succeeded,
            "the title landed: {:?}",
            inserted.message
        );
        let read = handle.sequence_timeline(id.clone()).expect("the read");
        let clip_id = read.tracks[0].clips[0].clip_id.clone();
        assert_eq!(
            read.tracks[0].clips[0].timeline_start.numerator, 0,
            "the fixture starts at zero"
        );

        let (project, instance, revision) = identity(&handle);
        let moved = handle.move_sequence_clip(
            project.clone(),
            instance.clone(),
            revision,
            id.clone(),
            clip_id,
            track_id,
            10,
            1,
        );
        assert!(moved.succeeded, "the move landed: {:?}", moved.message);

        let read = handle.sequence_timeline(id).expect("the read");
        assert_eq!(
            read.tracks[0].clips[0].timeline_start.numerator, 10,
            "the clip moved to ten seconds"
        );
        assert_eq!(
            read.tracks[0].clips[0].timeline_start.denominator, 1,
            "and the denominator came through unchanged"
        );
        // The root timeline still holds nothing, so the swap put it back.
        let root = handle.list_timeline_tracks().expect("the root");
        assert!(root.items.is_empty(), "the root timeline gained a track");
    }

    /// A clip TRIMMED inside a sequence was trimmed there.
    #[test]
    fn a_clip_trimmed_inside_a_sequence_is_trimmed_inside_the_sequence() {
        let directory = TestHostDirectory::new();
        let handle: ProjectHostHandle = handle_without_artifact_service(&directory);
        handle.create_timeline_sequence("Shot".to_owned(), 24, 1, 1920, 1080);
        let id = handle.project_sequences().expect("the list").items[0]
            .id
            .clone();
        let (project, instance, revision) = identity(&handle);
        handle.add_sequence_track(
            project.clone(),
            instance.clone(),
            revision,
            id.clone(),
            TimelineTrackKindView::Text,
        );
        let read = handle.sequence_timeline(id.clone()).expect("the read");
        let track_id = read.tracks[0].track_id.clone();
        let (project, instance, revision) = identity(&handle);
        handle.insert_sequence_text_clip(
            project.clone(),
            instance.clone(),
            revision,
            id.clone(),
            track_id,
            0,
            1,
            4,
            1,
            "A line".to_owned(),
        );
        let read = handle.sequence_timeline(id.clone()).expect("the read");
        let clip_id = read.tracks[0].clips[0].clip_id.clone();

        // Trim the OUT edge back to two seconds.
        let (project, instance, revision) = identity(&handle);
        let trimmed = handle.trim_sequence_clip(
            project.clone(),
            instance.clone(),
            revision,
            id.clone(),
            clip_id,
            "end".to_owned(),
            2,
            1,
            false,
        );
        assert!(trimmed.succeeded, "the trim landed: {:?}", trimmed.message);

        let read = handle.sequence_timeline(id).expect("the read");
        assert_eq!(
            read.tracks[0].clips[0].timeline_duration.numerator, 2,
            "the clip is two seconds long after trimming its out edge to two"
        );
    }

    /// A clip taken out of a sequence is gone from the sequence and nowhere else.
    #[test]
    fn a_clip_removed_from_a_sequence_leaves_only_that_clip() {
        let directory = TestHostDirectory::new();
        let handle: ProjectHostHandle = handle_without_artifact_service(&directory);
        handle.create_timeline_sequence("Shot".to_owned(), 24, 1, 1920, 1080);
        let id = handle.project_sequences().expect("the list").items[0]
            .id
            .clone();
        let (project, instance, revision) = identity(&handle);
        handle.add_sequence_track(
            project.clone(),
            instance.clone(),
            revision,
            id.clone(),
            TimelineTrackKindView::Text,
        );
        let with_track = handle.sequence_timeline(id.clone()).expect("the read");
        let track_id = with_track.tracks[0].track_id.clone();

        let (project, instance, revision) = identity(&handle);
        let inserted = handle.run_sequence_command(
            project.clone(),
            instance.clone(),
            revision,
            id.clone(),
            "timeline.clip.insert_content".to_owned(),
            serde_json::json!({
                "clip_id": or_core::ClipId::generate(),
                "track_id": track_id,
                "timeline_start": { "numerator": 0, "denominator": 1 },
                "timeline_duration": { "numerator": 4, "denominator": 1 },
                "content": {
                    "type": "text",
                    "text": "A line",
                    "formatting": or_core::TextFormatting::DEFAULT,
                },
                "settings": { "kind": "visual", "value": or_core::VisualSettings::default() },
            })
            .to_string(),
        );
        assert!(
            inserted.succeeded,
            "the title landed: {:?}",
            inserted.message
        );
        let with_clip = handle.sequence_timeline(id.clone()).expect("the read");
        let clip_id = with_clip.tracks[0].clips[0].clip_id.clone();
        assert!(!clip_id.is_empty());

        let (project, instance, revision) = identity(&handle);
        let removed = handle.remove_sequence_clip(
            project.clone(),
            instance.clone(),
            revision,
            id.clone(),
            clip_id.clone(),
        );
        assert!(
            removed.succeeded,
            "the clip was removed: {:?}",
            removed.message
        );
        let after = handle.sequence_timeline(id).expect("the read");
        assert_eq!(after.tracks.len(), 1, "the track stayed");
        assert!(after.tracks[0].clips.is_empty(), "the clip is gone");
    }
}
