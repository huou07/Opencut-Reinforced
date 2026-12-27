use crate::{
    ClipContent, ClipId, ClipSettings, MarkerId, MediaId, MediaItem, ProjectDocument, ProjectId,
    ProjectInstanceId, ProjectRevision, RationalRate, RationalTime, SequenceCanvas, TimeRange,
    TimelineClip, TimelineMarker, TimelineTrack, TrackId, TrackKind, TrackState,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{error::Error, fmt};

use super::timeline::ensure_media_matches_at;
use super::timeline::*;
use super::*;

/// Static discovery information for a command implemented by the core.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct CommandDescriptor {
    pub id: &'static str,
    pub schema_version: u64,
    pub mutates_project: bool,
    pub allowed_in_transaction: bool,
}

/// Static discovery information for a query implemented by the core.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct QueryDescriptor {
    pub id: &'static str,
    pub schema_version: u64,
}

pub(super) const COMMANDS: [CommandDescriptor; 49] = [
    CommandDescriptor {
        id: PROJECT_RENAME_ID,
        schema_version: OPERATION_SCHEMA_VERSION,
        mutates_project: true,
        allowed_in_transaction: true,
    },
    CommandDescriptor {
        id: HISTORY_UNDO_ID,
        schema_version: OPERATION_SCHEMA_VERSION,
        mutates_project: true,
        allowed_in_transaction: false,
    },
    CommandDescriptor {
        id: HISTORY_REDO_ID,
        schema_version: OPERATION_SCHEMA_VERSION,
        mutates_project: true,
        allowed_in_transaction: false,
    },
    CommandDescriptor {
        id: MEDIA_ADD_ID,
        schema_version: OPERATION_SCHEMA_VERSION,
        mutates_project: true,
        allowed_in_transaction: false,
    },
    CommandDescriptor {
        id: MEDIA_REMOVE_ID,
        schema_version: OPERATION_SCHEMA_VERSION,
        mutates_project: true,
        allowed_in_transaction: false,
    },
    CommandDescriptor {
        id: MEDIA_RELINK_ID,
        schema_version: OPERATION_SCHEMA_VERSION,
        mutates_project: true,
        allowed_in_transaction: false,
    },
    CommandDescriptor {
        id: MEDIA_SET_GENERATION_ID,
        schema_version: OPERATION_SCHEMA_VERSION,
        mutates_project: true,
        allowed_in_transaction: false,
    },
    CommandDescriptor {
        id: PROJECT_AI_GENERATION_SET_ID,
        schema_version: OPERATION_SCHEMA_VERSION,
        mutates_project: true,
        allowed_in_transaction: false,
    },
    CommandDescriptor {
        id: PROJECT_AGENT_CONTEXT_NOTES_ID,
        schema_version: OPERATION_SCHEMA_VERSION,
        mutates_project: true,
        allowed_in_transaction: false,
    },
    CommandDescriptor {
        id: PROJECT_AGENT_CONTEXT_REFRESH_ID,
        schema_version: OPERATION_SCHEMA_VERSION,
        mutates_project: true,
        allowed_in_transaction: false,
    },
    CommandDescriptor {
        id: PROJECT_ASSISTANT_SESSION_UPSERT_ID,
        schema_version: OPERATION_SCHEMA_VERSION,
        mutates_project: true,
        allowed_in_transaction: false,
    },
    CommandDescriptor {
        id: PROJECT_ASSISTANT_SESSION_REMOVE_ID,
        schema_version: OPERATION_SCHEMA_VERSION,
        mutates_project: true,
        allowed_in_transaction: false,
    },
    CommandDescriptor {
        id: PROJECT_AUTHORING_SOURCE_WRITE_ID,
        schema_version: OPERATION_SCHEMA_VERSION,
        mutates_project: true,
        allowed_in_transaction: false,
    },
    CommandDescriptor {
        id: TIMELINE_TRACK_ADD_ID,
        schema_version: 2,
        mutates_project: true,
        allowed_in_transaction: false,
    },
    CommandDescriptor {
        id: TIMELINE_TRACK_REMOVE_ID,
        schema_version: OPERATION_SCHEMA_VERSION,
        mutates_project: true,
        allowed_in_transaction: false,
    },
    CommandDescriptor {
        id: TIMELINE_TRACK_MOVE_ID,
        schema_version: OPERATION_SCHEMA_VERSION,
        mutates_project: true,
        allowed_in_transaction: false,
    },
    CommandDescriptor {
        id: TIMELINE_CLIP_INSERT_ID,
        schema_version: OPERATION_SCHEMA_VERSION,
        mutates_project: true,
        allowed_in_transaction: false,
    },
    CommandDescriptor {
        id: TIMELINE_TRACK_SET_STATE_ID,
        schema_version: OPERATION_SCHEMA_VERSION,
        mutates_project: true,
        allowed_in_transaction: false,
    },
    CommandDescriptor {
        id: TIMELINE_CLIP_INSERT_CONTENT_ID,
        schema_version: OPERATION_SCHEMA_VERSION,
        mutates_project: true,
        allowed_in_transaction: false,
    },
    CommandDescriptor {
        id: TIMELINE_CAPTIONS_IMPORT_ID,
        schema_version: OPERATION_SCHEMA_VERSION,
        mutates_project: true,
        allowed_in_transaction: false,
    },
    CommandDescriptor {
        id: TIMELINE_CLIP_UPDATE_ID,
        schema_version: OPERATION_SCHEMA_VERSION,
        mutates_project: true,
        allowed_in_transaction: false,
    },
    CommandDescriptor {
        id: TIMELINE_CLIP_MOVE_ID,
        schema_version: OPERATION_SCHEMA_VERSION,
        mutates_project: true,
        allowed_in_transaction: false,
    },
    CommandDescriptor {
        id: TIMELINE_CLIPS_MOVE_ID,
        schema_version: OPERATION_SCHEMA_VERSION,
        mutates_project: true,
        allowed_in_transaction: false,
    },
    CommandDescriptor {
        id: TIMELINE_CLIP_DELETE_ID,
        schema_version: OPERATION_SCHEMA_VERSION,
        mutates_project: true,
        allowed_in_transaction: false,
    },
    CommandDescriptor {
        id: TIMELINE_CLIP_TRIM_ID,
        schema_version: OPERATION_SCHEMA_VERSION,
        mutates_project: true,
        allowed_in_transaction: false,
    },
    CommandDescriptor {
        id: TIMELINE_CLIP_RESIZE_ID,
        schema_version: OPERATION_SCHEMA_VERSION,
        mutates_project: true,
        allowed_in_transaction: false,
    },
    CommandDescriptor {
        id: TIMELINE_CLIP_SLIP_ID,
        schema_version: OPERATION_SCHEMA_VERSION,
        mutates_project: true,
        allowed_in_transaction: false,
    },
    CommandDescriptor {
        id: TIMELINE_CLIP_ROLL_ID,
        schema_version: OPERATION_SCHEMA_VERSION,
        mutates_project: true,
        allowed_in_transaction: false,
    },
    CommandDescriptor {
        id: TIMELINE_CLIP_SLIDE_ID,
        schema_version: OPERATION_SCHEMA_VERSION,
        mutates_project: true,
        allowed_in_transaction: false,
    },
    CommandDescriptor {
        id: TIMELINE_CLIP_SPLIT_ID,
        schema_version: OPERATION_SCHEMA_VERSION,
        mutates_project: true,
        allowed_in_transaction: false,
    },
    CommandDescriptor {
        id: TIMELINE_CLIP_DUCK_ID,
        schema_version: OPERATION_SCHEMA_VERSION,
        mutates_project: true,
        allowed_in_transaction: false,
    },
    CommandDescriptor {
        id: TIMELINE_CLIP_RIPPLE_DELETE_ID,
        schema_version: OPERATION_SCHEMA_VERSION,
        mutates_project: true,
        allowed_in_transaction: false,
    },
    CommandDescriptor {
        id: TIMELINE_MARKER_ADD_ID,
        schema_version: OPERATION_SCHEMA_VERSION,
        mutates_project: true,
        allowed_in_transaction: false,
    },
    CommandDescriptor {
        id: TIMELINE_MARKER_MOVE_ID,
        schema_version: OPERATION_SCHEMA_VERSION,
        mutates_project: true,
        allowed_in_transaction: false,
    },
    CommandDescriptor {
        id: TIMELINE_MARKER_RENAME_ID,
        schema_version: OPERATION_SCHEMA_VERSION,
        mutates_project: true,
        allowed_in_transaction: false,
    },
    CommandDescriptor {
        id: TIMELINE_MARKER_DELETE_ID,
        schema_version: OPERATION_SCHEMA_VERSION,
        mutates_project: true,
        allowed_in_transaction: false,
    },
    CommandDescriptor {
        id: TIMELINE_SEQUENCE_SET_FRAME_RATE_ID,
        schema_version: OPERATION_SCHEMA_VERSION,
        mutates_project: true,
        allowed_in_transaction: false,
    },
    CommandDescriptor {
        id: TIMELINE_SEQUENCE_SET_CANVAS_ID,
        schema_version: OPERATION_SCHEMA_VERSION,
        mutates_project: true,
        allowed_in_transaction: false,
    },
    CommandDescriptor {
        id: TIMELINE_SEQUENCE_SET_SHUTTER_ID,
        schema_version: OPERATION_SCHEMA_VERSION,
        mutates_project: true,
        allowed_in_transaction: false,
    },
    CommandDescriptor {
        id: TIMELINE_MASTER_SET_ID,
        schema_version: OPERATION_SCHEMA_VERSION,
        mutates_project: true,
        allowed_in_transaction: false,
    },
    CommandDescriptor {
        id: TIMELINE_BUSES_SET_ID,
        schema_version: OPERATION_SCHEMA_VERSION,
        mutates_project: true,
        allowed_in_transaction: false,
    },
    CommandDescriptor {
        id: TIMELINE_SEQUENCES_CREATE_ID,
        schema_version: OPERATION_SCHEMA_VERSION,
        mutates_project: true,
        allowed_in_transaction: false,
    },
    CommandDescriptor {
        id: SHADER_ADD_ID,
        schema_version: OPERATION_SCHEMA_VERSION,
        mutates_project: true,
        allowed_in_transaction: false,
    },
    CommandDescriptor {
        id: SHADER_UPDATE_ID,
        schema_version: OPERATION_SCHEMA_VERSION,
        mutates_project: true,
        allowed_in_transaction: false,
    },
    CommandDescriptor {
        id: SHADER_REMOVE_ID,
        schema_version: OPERATION_SCHEMA_VERSION,
        mutates_project: true,
        allowed_in_transaction: false,
    },
    CommandDescriptor {
        id: TIMELINE_SEQUENCES_RENAME_ID,
        schema_version: OPERATION_SCHEMA_VERSION,
        mutates_project: true,
        allowed_in_transaction: false,
    },
    CommandDescriptor {
        id: TIMELINE_SEQUENCES_REMOVE_ID,
        schema_version: OPERATION_SCHEMA_VERSION,
        mutates_project: true,
        allowed_in_transaction: false,
    },
    CommandDescriptor {
        id: TIMELINE_SEQUENCES_COMMAND_ID,
        schema_version: OPERATION_SCHEMA_VERSION,
        mutates_project: true,
        allowed_in_transaction: false,
    },
    CommandDescriptor {
        id: TIMELINE_CLIPS_LINK_ID,
        schema_version: OPERATION_SCHEMA_VERSION,
        mutates_project: true,
        allowed_in_transaction: false,
    },
];

pub(super) const QUERIES: [QueryDescriptor; 21] = [
    QueryDescriptor {
        id: PROJECT_SUMMARY_ID,
        schema_version: OPERATION_SCHEMA_VERSION,
    },
    QueryDescriptor {
        id: MEDIA_LIST_ID,
        schema_version: OPERATION_SCHEMA_VERSION,
    },
    QueryDescriptor {
        id: MEDIA_GET_ID,
        schema_version: OPERATION_SCHEMA_VERSION,
    },
    QueryDescriptor {
        id: TIMELINE_TRACKS_ID,
        schema_version: 2,
    },
    QueryDescriptor {
        id: TIMELINE_CLIPS_ID,
        schema_version: 2,
    },
    QueryDescriptor {
        id: TIMELINE_SNAP_ID,
        schema_version: 2,
    },
    QueryDescriptor {
        id: TIMELINE_MARKERS_ID,
        schema_version: OPERATION_SCHEMA_VERSION,
    },
    QueryDescriptor {
        id: TIMELINE_SEQUENCE_SETTINGS_ID,
        schema_version: OPERATION_SCHEMA_VERSION,
    },
    QueryDescriptor {
        id: PROJECT_AI_GENERATION_ID,
        schema_version: OPERATION_SCHEMA_VERSION,
    },
    QueryDescriptor {
        id: PROJECT_AGENT_CONTEXT_ID,
        schema_version: OPERATION_SCHEMA_VERSION,
    },
    QueryDescriptor {
        id: PROJECT_AUTHORING_BUNDLE_ID,
        schema_version: OPERATION_SCHEMA_VERSION,
    },
    QueryDescriptor {
        id: PROJECT_AUTHORING_SOURCE_ID,
        schema_version: OPERATION_SCHEMA_VERSION,
    },
    QueryDescriptor {
        id: PROJECT_ASSISTANT_SESSIONS_ID,
        schema_version: OPERATION_SCHEMA_VERSION,
    },
    QueryDescriptor {
        id: PROJECT_BUNDLE_VERIFY_ID,
        schema_version: OPERATION_SCHEMA_VERSION,
    },
    QueryDescriptor {
        id: PROJECT_SEQUENCES_ID,
        schema_version: OPERATION_SCHEMA_VERSION,
    },
    QueryDescriptor {
        id: PROJECT_SEQUENCE_TIMELINE_ID,
        schema_version: OPERATION_SCHEMA_VERSION,
    },
    QueryDescriptor {
        id: PROJECT_SHADERS_ID,
        schema_version: OPERATION_SCHEMA_VERSION,
    },
    QueryDescriptor {
        id: TIMELINE_PROBLEMS_ID,
        schema_version: OPERATION_SCHEMA_VERSION,
    },
    QueryDescriptor {
        id: TIMELINE_CLIP_ID,
        schema_version: OPERATION_SCHEMA_VERSION,
    },
    QueryDescriptor {
        id: PROJECT_VALIDATE_ID,
        schema_version: OPERATION_SCHEMA_VERSION,
    },
    QueryDescriptor {
        id: TIMELINE_OVERVIEW_ID,
        schema_version: OPERATION_SCHEMA_VERSION,
    },
];

/// Returns the deterministic catalog of currently supported commands.
pub fn command_catalog() -> &'static [CommandDescriptor] {
    &COMMANDS
}

/// Returns the deterministic catalog of currently supported queries.
pub fn query_catalog() -> &'static [QueryDescriptor] {
    &QUERIES
}

/// A versioned command request with typed project/session/revision preconditions.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommandEnvelope {
    pub command_id: String,
    pub schema_version: u64,
    pub project_id: ProjectId,
    pub project_instance_id: ProjectInstanceId,
    pub expected_project_revision: ProjectRevision,
    pub arguments: Value,
}

impl CommandEnvelope {
    pub fn rename_project(
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        expected_project_revision: ProjectRevision,
        name: impl Into<String>,
    ) -> Self {
        Self {
            command_id: PROJECT_RENAME_ID.to_owned(),
            schema_version: OPERATION_SCHEMA_VERSION,
            project_id,
            project_instance_id,
            expected_project_revision,
            arguments: serde_json::json!({ "name": name.into() }),
        }
    }

    pub fn add_media(
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        expected_project_revision: ProjectRevision,
        item: MediaItem,
    ) -> Self {
        Self {
            command_id: MEDIA_ADD_ID.to_owned(),
            schema_version: OPERATION_SCHEMA_VERSION,
            project_id,
            project_instance_id,
            expected_project_revision,
            arguments: serde_json::json!({ "item": item }),
        }
    }

    pub fn remove_media(
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        expected_project_revision: ProjectRevision,
        id: MediaId,
    ) -> Self {
        Self {
            command_id: MEDIA_REMOVE_ID.to_owned(),
            schema_version: OPERATION_SCHEMA_VERSION,
            project_id,
            project_instance_id,
            expected_project_revision,
            arguments: serde_json::json!({ "id": id }),
        }
    }

    pub fn relink_media(
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        expected_project_revision: ProjectRevision,
        item: MediaItem,
    ) -> Self {
        Self {
            command_id: MEDIA_RELINK_ID.to_owned(),
            schema_version: OPERATION_SCHEMA_VERSION,
            project_id,
            project_instance_id,
            expected_project_revision,
            arguments: serde_json::json!({ "item": item }),
        }
    }

    /// Records the resolution, frame rate and generation configuration a
    /// generated video was produced with, or clears the record.
    pub fn set_media_generation(
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        expected_project_revision: ProjectRevision,
        media_id: MediaId,
        generation: Option<crate::MediaGenerationMetadata>,
    ) -> Self {
        Self {
            command_id: MEDIA_SET_GENERATION_ID.to_owned(),
            schema_version: OPERATION_SCHEMA_VERSION,
            project_id,
            project_instance_id,
            expected_project_revision,
            arguments: serde_json::json!({
                "media_id": media_id,
                "generation": generation,
            }),
        }
    }

    pub fn set_agent_context_notes(
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        expected_project_revision: ProjectRevision,
        mode: &str,
        text: Option<&str>,
    ) -> Self {
        Self {
            command_id: PROJECT_AGENT_CONTEXT_NOTES_ID.to_owned(),
            schema_version: OPERATION_SCHEMA_VERSION,
            project_id,
            project_instance_id,
            expected_project_revision,
            arguments: serde_json::json!({
                "mode": mode,
                "text": text,
            }),
        }
    }

    pub fn upsert_assistant_session(
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        expected_project_revision: ProjectRevision,
        session: crate::ProjectAssistantSession,
    ) -> Self {
        Self {
            command_id: PROJECT_ASSISTANT_SESSION_UPSERT_ID.to_owned(),
            schema_version: OPERATION_SCHEMA_VERSION,
            project_id,
            project_instance_id,
            expected_project_revision,
            arguments: serde_json::json!({ "session": session }),
        }
    }

    pub fn write_authoring_source(
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        expected_project_revision: ProjectRevision,
        source_id: Option<&str>,
        path: Option<&str>,
        bytes_base64: String,
    ) -> Self {
        Self {
            command_id: PROJECT_AUTHORING_SOURCE_WRITE_ID.to_owned(),
            schema_version: OPERATION_SCHEMA_VERSION,
            project_id,
            project_instance_id,
            expected_project_revision,
            arguments: serde_json::json!({
                "source_id": source_id,
                "path": path,
                "content_base64": bytes_base64,
            }),
        }
    }

    /// Sets the project-level resolution and frame rate generated videos are
    /// produced at.
    pub fn set_project_ai_generation(
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        expected_project_revision: ProjectRevision,
        settings: crate::AiVideoGenerationSettings,
    ) -> Self {
        Self {
            command_id: PROJECT_AI_GENERATION_SET_ID.to_owned(),
            schema_version: OPERATION_SCHEMA_VERSION,
            project_id,
            project_instance_id,
            expected_project_revision,
            arguments: serde_json::json!({
                "width": settings.width,
                "height": settings.height,
                "frame_rate": settings.frame_rate,
            }),
        }
    }

    pub fn add_timeline_track(
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        expected_project_revision: ProjectRevision,
        track_id: TrackId,
        kind: TrackKind,
    ) -> Self {
        Self {
            command_id: TIMELINE_TRACK_ADD_ID.to_owned(),
            schema_version: 2,
            project_id,
            project_instance_id,
            expected_project_revision,
            arguments: serde_json::json!({ "track_id": track_id, "kind": kind }),
        }
    }

    pub fn set_timeline_track_state(
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        expected_project_revision: ProjectRevision,
        track_id: TrackId,
        state: TrackState,
    ) -> Self {
        Self {
            command_id: TIMELINE_TRACK_SET_STATE_ID.to_owned(),
            schema_version: OPERATION_SCHEMA_VERSION,
            project_id,
            project_instance_id,
            expected_project_revision,
            arguments: serde_json::json!({ "track_id": track_id, "state": state }),
        }
    }

    /// Links the named clips, or takes them out of whatever group they are in.
    pub fn set_timeline_clips_link(
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        expected_project_revision: ProjectRevision,
        clip_ids: Vec<ClipId>,
        link: Option<crate::LinkId>,
        unlink: bool,
    ) -> Self {
        Self {
            command_id: TIMELINE_CLIPS_LINK_ID.to_owned(),
            schema_version: OPERATION_SCHEMA_VERSION,
            project_id,
            project_instance_id,
            expected_project_revision,
            arguments: serde_json::json!({
                "clip_ids": clip_ids,
                "link": link,
                "unlink": unlink,
            }),
        }
    }

    pub fn remove_timeline_track(
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        expected_project_revision: ProjectRevision,
        track_id: TrackId,
    ) -> Self {
        Self {
            command_id: TIMELINE_TRACK_REMOVE_ID.to_owned(),
            schema_version: OPERATION_SCHEMA_VERSION,
            project_id,
            project_instance_id,
            expected_project_revision,
            arguments: serde_json::json!({ "track_id": track_id }),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn insert_timeline_clip(
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        expected_project_revision: ProjectRevision,
        clip_id: ClipId,
        track_id: TrackId,
        media_id: MediaId,
        timeline_start: RationalTime,
        source_range: TimeRange,
    ) -> Self {
        Self::insert_timeline_clip_with_mode(
            project_id,
            project_instance_id,
            expected_project_revision,
            clip_id,
            track_id,
            media_id,
            timeline_start,
            source_range,
            TimelineEditMode::Insert,
            None,
        )
    }

    /// Inserts a clip with an explicit edit mode.
    ///
    /// The mode is an input, not project state: the same project can be edited in
    /// either mode, and a client's mode choice is its own presentation state.
    /// `overwrite_split_clip_id` is only read by overwrite when the new span lands
    /// strictly inside one existing clip; without it the command refuses.
    #[allow(clippy::too_many_arguments)]
    pub fn insert_timeline_clip_with_mode(
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        expected_project_revision: ProjectRevision,
        clip_id: ClipId,
        track_id: TrackId,
        media_id: MediaId,
        timeline_start: RationalTime,
        source_range: TimeRange,
        mode: TimelineEditMode,
        overwrite_split_clip_id: Option<ClipId>,
    ) -> Self {
        let mut arguments = serde_json::json!({
            "clip_id": clip_id,
            "track_id": track_id,
            "media_id": media_id,
            "timeline_start": timeline_start,
            "source_range": source_range,
            "mode": mode.as_wire(),
        });
        if let Some(split_clip_id) = overwrite_split_clip_id {
            arguments["overwrite_split_clip_id"] = serde_json::json!(split_clip_id);
        }
        Self {
            command_id: TIMELINE_CLIP_INSERT_ID.to_owned(),
            schema_version: OPERATION_SCHEMA_VERSION,
            project_id,
            project_instance_id,
            expected_project_revision,
            arguments,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn insert_timeline_clip_content(
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        expected_project_revision: ProjectRevision,
        clip_id: ClipId,
        track_id: TrackId,
        timeline_start: RationalTime,
        timeline_duration: RationalTime,
        content: ClipContent,
        settings: ClipSettings,
    ) -> Self {
        Self {
            command_id: TIMELINE_CLIP_INSERT_CONTENT_ID.to_owned(),
            schema_version: OPERATION_SCHEMA_VERSION,
            project_id,
            project_instance_id,
            expected_project_revision,
            arguments: serde_json::json!({
                "clip_id": clip_id,
                "track_id": track_id,
                "timeline_start": timeline_start,
                "timeline_duration": timeline_duration,
                "content": content,
                "settings": settings,
            }),
        }
    }

    /// Imports a complete caption track as one revision-checked, undoable command.
    pub fn import_timeline_captions(
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        expected_project_revision: ProjectRevision,
        track_id: TrackId,
        clips: Vec<TimelineClipState>,
    ) -> Self {
        Self {
            command_id: TIMELINE_CAPTIONS_IMPORT_ID.to_owned(),
            schema_version: OPERATION_SCHEMA_VERSION,
            project_id,
            project_instance_id,
            expected_project_revision,
            arguments: serde_json::json!({ "track_id": track_id, "clips": clips }),
        }
    }

    pub fn update_timeline_clip(
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        expected_project_revision: ProjectRevision,
        clip_id: ClipId,
        timeline_duration: RationalTime,
        content: ClipContent,
        settings: ClipSettings,
    ) -> Self {
        Self {
            command_id: TIMELINE_CLIP_UPDATE_ID.to_owned(),
            schema_version: OPERATION_SCHEMA_VERSION,
            project_id,
            project_instance_id,
            expected_project_revision,
            arguments: serde_json::json!({
                "clip_id": clip_id,
                "timeline_duration": timeline_duration,
                "content": content,
                "settings": settings,
            }),
        }
    }

    /// Resizes one clip's timeline interval by moving one edge.
    ///
    /// The command carries the edge and its new timeline time; the core derives
    /// the new duration, keeps the opposite edge fixed, and adjusts a media
    /// clip's playback rate so its source span stays whole.
    pub fn resize_timeline_clip(
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        expected_project_revision: ProjectRevision,
        clip_id: ClipId,
        edge: TimelineTrimEdge,
        timeline_time: RationalTime,
    ) -> Self {
        Self {
            command_id: TIMELINE_CLIP_RESIZE_ID.to_owned(),
            schema_version: OPERATION_SCHEMA_VERSION,
            project_id,
            project_instance_id,
            expected_project_revision,
            arguments: serde_json::json!({
                "clip_id": clip_id,
                "edge": edge,
                "timeline_time": timeline_time,
            }),
        }
    }

    pub fn move_timeline_clip(
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        expected_project_revision: ProjectRevision,
        clip_id: ClipId,
        track_id: TrackId,
        timeline_start: RationalTime,
    ) -> Self {
        Self {
            command_id: TIMELINE_CLIP_MOVE_ID.to_owned(),
            schema_version: OPERATION_SCHEMA_VERSION,
            project_id,
            project_instance_id,
            expected_project_revision,
            arguments: serde_json::json!({
                "clip_id": clip_id,
                "track_id": track_id,
                "timeline_start": timeline_start,
            }),
        }
    }

    /// Moves every listed clip on one track by the same delta in a single step.
    pub fn move_timeline_clips(
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        expected_project_revision: ProjectRevision,
        track_id: TrackId,
        clip_ids: Vec<ClipId>,
        delta: RationalTime,
    ) -> Self {
        Self {
            command_id: TIMELINE_CLIPS_MOVE_ID.to_owned(),
            schema_version: OPERATION_SCHEMA_VERSION,
            project_id,
            project_instance_id,
            expected_project_revision,
            arguments: serde_json::json!({
                "track_id": track_id,
                "clip_ids": clip_ids,
                "delta": delta,
            }),
        }
    }

    pub fn delete_timeline_clip(
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        expected_project_revision: ProjectRevision,
        clip_id: ClipId,
    ) -> Self {
        Self {
            command_id: TIMELINE_CLIP_DELETE_ID.to_owned(),
            schema_version: OPERATION_SCHEMA_VERSION,
            project_id,
            project_instance_id,
            expected_project_revision,
            arguments: serde_json::json!({ "clip_id": clip_id }),
        }
    }

    pub fn trim_timeline_clip(
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        expected_project_revision: ProjectRevision,
        clip_id: ClipId,
        edge: TimelineTrimEdge,
        timeline_time: RationalTime,
    ) -> Self {
        Self::trim_timeline_clip_with_ripple(
            project_id,
            project_instance_id,
            expected_project_revision,
            clip_id,
            edge,
            timeline_time,
            false,
        )
    }

    /// Trims a clip's edge, optionally pulling every later clip on the track with
    /// it. `ripple` is an explicit input, never project state; an end edge is the
    /// only one ripple accepts, because a ripple-in has two defensible meanings.
    #[allow(clippy::too_many_arguments)]
    pub fn trim_timeline_clip_with_ripple(
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        expected_project_revision: ProjectRevision,
        clip_id: ClipId,
        edge: TimelineTrimEdge,
        timeline_time: RationalTime,
        ripple: bool,
    ) -> Self {
        Self {
            command_id: TIMELINE_CLIP_TRIM_ID.to_owned(),
            schema_version: OPERATION_SCHEMA_VERSION,
            project_id,
            project_instance_id,
            expected_project_revision,
            arguments: serde_json::json!({
                "clip_id": clip_id,
                "edge": edge,
                "timeline_time": timeline_time,
                "ripple": ripple,
            }),
        }
    }

    /// Moves a track to another position in the track list.
    pub fn move_timeline_track(
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        expected_project_revision: ProjectRevision,
        track_id: TrackId,
        to_index: usize,
    ) -> Self {
        Self {
            command_id: TIMELINE_TRACK_MOVE_ID.to_owned(),
            schema_version: OPERATION_SCHEMA_VERSION,
            project_id,
            project_instance_id,
            expected_project_revision,
            arguments: serde_json::json!({
                "track_id": track_id,
                "to_index": to_index,
            }),
        }
    }

    /// Moves a clip's source window by `delta` without moving the clip.
    pub fn slip_timeline_clip(
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        expected_project_revision: ProjectRevision,
        clip_id: ClipId,
        delta: RationalTime,
    ) -> Self {
        Self {
            command_id: TIMELINE_CLIP_SLIP_ID.to_owned(),
            schema_version: OPERATION_SCHEMA_VERSION,
            project_id,
            project_instance_id,
            expected_project_revision,
            arguments: serde_json::json!({
                "clip_id": clip_id,
                "delta": delta,
            }),
        }
    }

    /// Moves the boundary between two adjacent clips by `delta`.
    pub fn roll_timeline_clip(
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        expected_project_revision: ProjectRevision,
        clip_id: ClipId,
        delta: RationalTime,
    ) -> Self {
        Self {
            command_id: TIMELINE_CLIP_ROLL_ID.to_owned(),
            schema_version: OPERATION_SCHEMA_VERSION,
            project_id,
            project_instance_id,
            expected_project_revision,
            arguments: serde_json::json!({
                "clip_id": clip_id,
                "delta": delta,
            }),
        }
    }

    /// Moves a clip in time by `delta` and lets its neighbours absorb the move.
    pub fn slide_timeline_clip(
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        expected_project_revision: ProjectRevision,
        clip_id: ClipId,
        delta: RationalTime,
    ) -> Self {
        Self {
            command_id: TIMELINE_CLIP_SLIDE_ID.to_owned(),
            schema_version: OPERATION_SCHEMA_VERSION,
            project_id,
            project_instance_id,
            expected_project_revision,
            arguments: serde_json::json!({
                "clip_id": clip_id,
                "delta": delta,
            }),
        }
    }

    pub fn split_timeline_clip(
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        expected_project_revision: ProjectRevision,
        clip_id: ClipId,
        new_clip_id: ClipId,
        timeline_time: RationalTime,
    ) -> Self {
        Self {
            command_id: TIMELINE_CLIP_SPLIT_ID.to_owned(),
            schema_version: OPERATION_SCHEMA_VERSION,
            project_id,
            project_instance_id,
            expected_project_revision,
            arguments: serde_json::json!({
                "clip_id": clip_id,
                "new_clip_id": new_clip_id,
                "timeline_time": timeline_time,
            }),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn duck_timeline_clip(
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        expected_project_revision: ProjectRevision,
        track_id: TrackId,
        clip_id: ClipId,
        voice_track_id: TrackId,
        duck_millidecibels: i32,
    ) -> Self {
        Self {
            command_id: TIMELINE_CLIP_DUCK_ID.to_owned(),
            schema_version: OPERATION_SCHEMA_VERSION,
            project_id,
            project_instance_id,
            expected_project_revision,
            arguments: serde_json::json!({
                "track_id": track_id,
                "clip_id": clip_id,
                "voice_track_id": voice_track_id,
                "duck_millidecibels": duck_millidecibels,
            }),
        }
    }

    pub fn ripple_delete_timeline_clip(
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        expected_project_revision: ProjectRevision,
        clip_id: ClipId,
    ) -> Self {
        Self {
            command_id: TIMELINE_CLIP_RIPPLE_DELETE_ID.to_owned(),
            schema_version: OPERATION_SCHEMA_VERSION,
            project_id,
            project_instance_id,
            expected_project_revision,
            arguments: serde_json::json!({ "clip_id": clip_id }),
        }
    }

    pub fn add_timeline_marker(
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        expected_project_revision: ProjectRevision,
        marker_id: MarkerId,
        timeline_time: RationalTime,
        label: impl Into<String>,
    ) -> Self {
        Self {
            command_id: TIMELINE_MARKER_ADD_ID.to_owned(),
            schema_version: OPERATION_SCHEMA_VERSION,
            project_id,
            project_instance_id,
            expected_project_revision,
            arguments: serde_json::json!({
                "marker_id": marker_id,
                "timeline_time": timeline_time,
                "label": label.into(),
            }),
        }
    }

    pub fn move_timeline_marker(
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        expected_project_revision: ProjectRevision,
        marker_id: MarkerId,
        timeline_time: RationalTime,
    ) -> Self {
        Self {
            command_id: TIMELINE_MARKER_MOVE_ID.to_owned(),
            schema_version: OPERATION_SCHEMA_VERSION,
            project_id,
            project_instance_id,
            expected_project_revision,
            arguments: serde_json::json!({
                "marker_id": marker_id,
                "timeline_time": timeline_time,
            }),
        }
    }

    pub fn rename_timeline_marker(
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        expected_project_revision: ProjectRevision,
        marker_id: MarkerId,
        label: impl Into<String>,
    ) -> Self {
        Self {
            command_id: TIMELINE_MARKER_RENAME_ID.to_owned(),
            schema_version: OPERATION_SCHEMA_VERSION,
            project_id,
            project_instance_id,
            expected_project_revision,
            arguments: serde_json::json!({
                "marker_id": marker_id,
                "label": label.into(),
            }),
        }
    }

    pub fn delete_timeline_marker(
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        expected_project_revision: ProjectRevision,
        marker_id: MarkerId,
    ) -> Self {
        Self {
            command_id: TIMELINE_MARKER_DELETE_ID.to_owned(),
            schema_version: OPERATION_SCHEMA_VERSION,
            project_id,
            project_instance_id,
            expected_project_revision,
            arguments: serde_json::json!({ "marker_id": marker_id }),
        }
    }

    pub fn set_timeline_sequence_frame_rate(
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        expected_project_revision: ProjectRevision,
        sequence_frame_rate: Option<RationalRate>,
    ) -> Self {
        Self {
            command_id: TIMELINE_SEQUENCE_SET_FRAME_RATE_ID.to_owned(),
            schema_version: OPERATION_SCHEMA_VERSION,
            project_id,
            project_instance_id,
            expected_project_revision,
            arguments: serde_json::json!({ "sequence_frame_rate": sequence_frame_rate }),
        }
    }

    pub fn set_timeline_sequence_canvas(
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        expected_project_revision: ProjectRevision,
        sequence_canvas: Option<SequenceCanvas>,
    ) -> Self {
        Self {
            command_id: TIMELINE_SEQUENCE_SET_CANVAS_ID.to_owned(),
            schema_version: OPERATION_SCHEMA_VERSION,
            project_id,
            project_instance_id,
            expected_project_revision,
            arguments: serde_json::json!({ "sequence_canvas": sequence_canvas }),
        }
    }

    /// Sets how long each output frame's shutter stays open.
    ///
    /// The width is in parts per ten thousand of one frame interval: 5 000 is the
    /// 180-degree shutter a camera person names, and 0 closes the shutter so every
    /// frame is a single instant.
    pub fn set_timeline_shutter(
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        expected_project_revision: ProjectRevision,
        fraction_basis_points: u16,
    ) -> Self {
        Self {
            command_id: TIMELINE_SEQUENCE_SET_SHUTTER_ID.to_owned(),
            schema_version: OPERATION_SCHEMA_VERSION,
            project_id,
            project_instance_id,
            expected_project_revision,
            arguments: serde_json::json!({ "fraction_basis_points": fraction_basis_points }),
        }
    }

    pub fn set_timeline_master(
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        expected_project_revision: ProjectRevision,
        master: crate::MasterBus,
    ) -> Self {
        Self {
            command_id: TIMELINE_MASTER_SET_ID.to_owned(),
            schema_version: OPERATION_SCHEMA_VERSION,
            project_id,
            project_instance_id,
            expected_project_revision,
            arguments: serde_json::json!({ "master": master }),
        }
    }

    pub fn set_timeline_buses(
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        expected_project_revision: ProjectRevision,
        buses: Vec<crate::AudioBus>,
    ) -> Self {
        Self {
            command_id: TIMELINE_BUSES_SET_ID.to_owned(),
            schema_version: OPERATION_SCHEMA_VERSION,
            project_id,
            project_instance_id,
            expected_project_revision,
            arguments: serde_json::json!({ "buses": buses }),
        }
    }

    /// Creates an empty sequence a compound clip can then name.
    ///
    /// A CREATION verb rather than a whole-set one, because a sequence carries a
    /// whole timeline and a timeline is not a command argument — it is edited clip by
    /// clip through the same commands the root timeline uses. What a sequence needs
    /// at birth is the three things a person decides before drawing in it: its name,
    /// its frame rate and its canvas.
    pub fn create_timeline_sequence(
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        expected_project_revision: ProjectRevision,
        sequence_id: crate::SequenceId,
        name: String,
        frame_rate: RationalRate,
        canvas: SequenceCanvas,
    ) -> Self {
        Self {
            command_id: TIMELINE_SEQUENCES_CREATE_ID.to_owned(),
            schema_version: OPERATION_SCHEMA_VERSION,
            project_id,
            project_instance_id,
            expected_project_revision,
            arguments: serde_json::json!({
                "sequence_id": sequence_id,
                "name": name,
                "frame_rate": frame_rate,
                "canvas": canvas,
            }),
        }
    }

    /// Adds a shader to the project's library.
    ///
    /// A CREATION verb rather than a whole-set one, for the same reason a sequence is:
    /// one shader is added or edited at a time by a person in an editor, and posting
    /// the whole library would make two editors overwrite each other's work.
    pub fn add_shader(
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        expected_project_revision: ProjectRevision,
        shader_id: crate::ShaderId,
        name: String,
        source: String,
    ) -> Self {
        Self {
            command_id: SHADER_ADD_ID.to_owned(),
            schema_version: OPERATION_SCHEMA_VERSION,
            project_id,
            project_instance_id,
            expected_project_revision,
            arguments: serde_json::json!({
                "shader_id": shader_id,
                "name": name,
                "source": source,
            }),
        }
    }

    /// Replaces a held shader's name and source.
    pub fn update_shader(
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        expected_project_revision: ProjectRevision,
        shader_id: crate::ShaderId,
        name: String,
        source: String,
    ) -> Self {
        Self {
            command_id: SHADER_UPDATE_ID.to_owned(),
            schema_version: OPERATION_SCHEMA_VERSION,
            project_id,
            project_instance_id,
            expected_project_revision,
            arguments: serde_json::json!({
                "shader_id": shader_id,
                "name": name,
                "source": source,
            }),
        }
    }

    /// Removes a shader, refusing while any layer still names it.
    pub fn remove_shader(
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        expected_project_revision: ProjectRevision,
        shader_id: crate::ShaderId,
    ) -> Self {
        Self {
            command_id: SHADER_REMOVE_ID.to_owned(),
            schema_version: OPERATION_SCHEMA_VERSION,
            project_id,
            project_instance_id,
            expected_project_revision,
            arguments: serde_json::json!({ "shader_id": shader_id }),
        }
    }

    /// Removes a sequence, refusing while any compound clip still names it.
    pub fn remove_timeline_sequence(
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        expected_project_revision: ProjectRevision,
        sequence_id: crate::SequenceId,
    ) -> Self {
        Self {
            command_id: TIMELINE_SEQUENCES_REMOVE_ID.to_owned(),
            schema_version: OPERATION_SCHEMA_VERSION,
            project_id,
            project_instance_id,
            expected_project_revision,
            arguments: serde_json::json!({ "sequence_id": sequence_id }),
        }
    }

    /// Gives a held sequence a different name.
    pub fn rename_timeline_sequence(
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        expected_project_revision: ProjectRevision,
        sequence_id: crate::SequenceId,
        name: String,
    ) -> Self {
        Self {
            command_id: TIMELINE_SEQUENCES_RENAME_ID.to_owned(),
            schema_version: OPERATION_SCHEMA_VERSION,
            project_id,
            project_instance_id,
            expected_project_revision,
            arguments: serde_json::json!({ "sequence_id": sequence_id, "name": name }),
        }
    }

    pub fn undo(
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        expected_project_revision: ProjectRevision,
    ) -> Self {
        history_envelope(
            HISTORY_UNDO_ID,
            project_id,
            project_instance_id,
            expected_project_revision,
        )
    }

    pub fn redo(
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        expected_project_revision: ProjectRevision,
    ) -> Self {
        history_envelope(
            HISTORY_REDO_ID,
            project_id,
            project_instance_id,
            expected_project_revision,
        )
    }
}

fn history_envelope(
    command_id: &str,
    project_id: ProjectId,
    project_instance_id: ProjectInstanceId,
    expected_project_revision: ProjectRevision,
) -> CommandEnvelope {
    CommandEnvelope {
        command_id: command_id.to_owned(),
        schema_version: OPERATION_SCHEMA_VERSION,
        project_id,
        project_instance_id,
        expected_project_revision,
        arguments: serde_json::json!({}),
    }
}

/// A child operation in a grouped transaction. State preconditions live on the transaction.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommandCall {
    pub command_id: String,
    pub schema_version: u64,
    pub arguments: Value,
}

/// A versioned atomic group of command calls.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TransactionEnvelope {
    pub schema_version: u64,
    pub project_id: ProjectId,
    pub project_instance_id: ProjectInstanceId,
    pub expected_project_revision: ProjectRevision,
    pub commands: Vec<CommandCall>,
}

/// A read-only query request for the active project session.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QueryEnvelope {
    pub query_id: String,
    pub schema_version: u64,
    pub project_id: ProjectId,
    pub project_instance_id: ProjectInstanceId,
    pub arguments: Value,
}

impl QueryEnvelope {
    pub fn media_get(
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        media_id: MediaId,
    ) -> Self {
        Self {
            query_id: MEDIA_GET_ID.to_owned(),
            schema_version: OPERATION_SCHEMA_VERSION,
            project_id,
            project_instance_id,
            arguments: serde_json::json!({ "media_id": media_id }),
        }
    }

    /// A page of the library, optionally narrowed to names containing `query`.
    ///
    /// `query` is written only when there is one, so a request with no search stays
    /// byte-identical to the one this build sent before searching existed — a
    /// difference nobody would notice until a stored request stopped matching.
    pub fn media_list(
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        offset: usize,
        limit: usize,
        query: Option<&str>,
    ) -> Self {
        let mut arguments = serde_json::json!({ "offset": offset, "limit": limit });
        if let Some(query) = query {
            arguments["query"] = serde_json::Value::String(query.to_owned());
        }
        Self {
            query_id: MEDIA_LIST_ID.to_owned(),
            schema_version: OPERATION_SCHEMA_VERSION,
            project_id,
            project_instance_id,
            arguments,
        }
    }

    pub fn timeline_tracks(project_id: ProjectId, project_instance_id: ProjectInstanceId) -> Self {
        Self {
            query_id: TIMELINE_TRACKS_ID.to_owned(),
            schema_version: OPERATION_SCHEMA_VERSION,
            project_id,
            project_instance_id,
            arguments: serde_json::json!({}),
        }
    }

    pub fn timeline_tracks_v2(
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
    ) -> Self {
        Self {
            query_id: TIMELINE_TRACKS_ID.to_owned(),
            schema_version: 2,
            project_id,
            project_instance_id,
            arguments: serde_json::json!({}),
        }
    }

    pub fn timeline_clips(
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        track_id: TrackId,
        offset: usize,
        limit: usize,
    ) -> Self {
        Self {
            query_id: TIMELINE_CLIPS_ID.to_owned(),
            schema_version: OPERATION_SCHEMA_VERSION,
            project_id,
            project_instance_id,
            arguments: serde_json::json!({
                "track_id": track_id,
                "offset": offset,
                "limit": limit,
            }),
        }
    }

    pub fn timeline_clips_v2(
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        track_id: TrackId,
        offset: usize,
        limit: usize,
    ) -> Self {
        Self {
            query_id: TIMELINE_CLIPS_ID.to_owned(),
            schema_version: 2,
            project_id,
            project_instance_id,
            arguments: serde_json::json!({
                "track_id": track_id,
                "offset": offset,
                "limit": limit,
            }),
        }
    }

    pub fn timeline_snap(
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        operation: TimelineSnapOperation,
        clip_id: ClipId,
        target_track_id: Option<TrackId>,
        target_time: RationalTime,
    ) -> Self {
        Self {
            query_id: TIMELINE_SNAP_ID.to_owned(),
            schema_version: OPERATION_SCHEMA_VERSION,
            project_id,
            project_instance_id,
            arguments: serde_json::json!({
                "operation": operation,
                "clip_id": clip_id,
                "target_track_id": target_track_id,
                "target_time": target_time,
            }),
        }
    }

    pub fn timeline_snap_v2(
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        operation: TimelineSnapOperation,
        clip_id: ClipId,
        target_track_id: Option<TrackId>,
        target_time: RationalTime,
    ) -> Self {
        Self {
            query_id: TIMELINE_SNAP_ID.to_owned(),
            schema_version: 2,
            project_id,
            project_instance_id,
            arguments: serde_json::json!({
                "operation": operation,
                "clip_id": clip_id,
                "target_track_id": target_track_id,
                "target_time": target_time,
            }),
        }
    }

    pub fn timeline_markers(
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        offset: usize,
        limit: usize,
    ) -> Self {
        Self {
            query_id: TIMELINE_MARKERS_ID.to_owned(),
            schema_version: OPERATION_SCHEMA_VERSION,
            project_id,
            project_instance_id,
            arguments: serde_json::json!({ "offset": offset, "limit": limit }),
        }
    }

    pub fn project_sequence_timeline(
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        sequence_id: crate::SequenceId,
    ) -> Self {
        Self {
            query_id: PROJECT_SEQUENCE_TIMELINE_ID.to_owned(),
            schema_version: OPERATION_SCHEMA_VERSION,
            project_id,
            project_instance_id,
            arguments: serde_json::json!({ "sequence_id": sequence_id }),
        }
    }

    pub fn project_sequences(
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
    ) -> Self {
        Self {
            query_id: PROJECT_SEQUENCES_ID.to_owned(),
            schema_version: OPERATION_SCHEMA_VERSION,
            project_id,
            project_instance_id,
            arguments: serde_json::json!({}),
        }
    }

    pub fn project_shaders(project_id: ProjectId, project_instance_id: ProjectInstanceId) -> Self {
        Self {
            query_id: PROJECT_SHADERS_ID.to_owned(),
            schema_version: OPERATION_SCHEMA_VERSION,
            project_id,
            project_instance_id,
            arguments: serde_json::json!({}),
        }
    }

    pub fn timeline_sequence_settings(
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
    ) -> Self {
        Self {
            query_id: TIMELINE_SEQUENCE_SETTINGS_ID.to_owned(),
            schema_version: OPERATION_SCHEMA_VERSION,
            project_id,
            project_instance_id,
            arguments: serde_json::json!({}),
        }
    }

    pub fn project_ai_generation(
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
    ) -> Self {
        Self {
            query_id: PROJECT_AI_GENERATION_ID.to_owned(),
            schema_version: OPERATION_SCHEMA_VERSION,
            project_id,
            project_instance_id,
            arguments: serde_json::json!({}),
        }
    }

    pub fn project_agent_context(
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
    ) -> Self {
        Self {
            query_id: PROJECT_AGENT_CONTEXT_ID.to_owned(),
            schema_version: OPERATION_SCHEMA_VERSION,
            project_id,
            project_instance_id,
            arguments: serde_json::json!({}),
        }
    }

    pub fn project_assistant_sessions(
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        session_id: Option<&str>,
        query: Option<&str>,
    ) -> Self {
        Self {
            query_id: PROJECT_ASSISTANT_SESSIONS_ID.to_owned(),
            schema_version: OPERATION_SCHEMA_VERSION,
            project_id,
            project_instance_id,
            arguments: serde_json::json!({
                "session_id": session_id,
                "query": query,
            }),
        }
    }
}

/// Serializable application representation of one canonical timeline clip.
///
/// This is deliberately separate from the private `.orproj` codec structures.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TimelineClipState {
    pub clip_id: ClipId,
    pub timeline_start: RationalTime,
    pub timeline_duration: RationalTime,
    pub content: ClipContent,
    pub settings: ClipSettings,
    /// The group this clip moves with, when it belongs to one. Absent from a
    /// serialized clip that is not linked, so a payload written before links
    /// existed still decodes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<crate::LinkId>,
}

impl From<&TimelineClip> for TimelineClipState {
    fn from(clip: &TimelineClip) -> Self {
        Self {
            clip_id: clip.id(),
            timeline_start: clip.timeline_start(),
            timeline_duration: clip.timeline_duration(),
            content: clip.content().clone(),
            settings: clip.settings().clone(),
            link: clip.link(),
        }
    }
}

impl TimelineClipState {
    pub fn media_id(&self) -> Option<MediaId> {
        self.content.media_id()
    }

    pub fn source_range(&self) -> Option<TimeRange> {
        self.content.source_range()
    }

    pub(super) fn into_domain(self) -> TimelineClip {
        TimelineClip::from_content_for_command(
            self.clip_id,
            self.timeline_start,
            self.timeline_duration,
            self.content,
            self.settings,
        )
        .with_link_for_command(self.link)
    }

    /// This clip as a piece of an edit that re-cuts it at `head` from its own
    /// start and keeps `duration` of it.
    ///
    /// Every command that shortens or divides a clip goes through here, so the
    /// settings a piece keeps are decided in one place. Keyframes, transitions
    /// and audio fades are measured from the clip start, so a verbatim copy is
    /// only right for the piece that begins at frame zero; a piece cut out of
    /// the middle rebases them onto its own span. `keeps_entrance`/`keeps_exit`
    /// say whether the piece owns the clip's original first/last frame. Callers
    /// that only move a boundary pass `true` to both, because the clip's outer
    /// edges are unchanged there.
    pub(super) fn recut(
        &self,
        head: RationalTime,
        duration: RationalTime,
        content: ClipContent,
        keeps_entrance: bool,
        keeps_exit: bool,
    ) -> Self {
        // The caller has already computed the piece's content, so it is moved in
        // rather than cloned and replaced: a title's text is a `String`, and the
        // old copy was allocated only to be dropped one line later.
        Self {
            clip_id: self.clip_id,
            timeline_start: self.timeline_start,
            timeline_duration: duration,
            content,
            // A piece of a linked clip stays in the same group: splitting a
            // picture away from its sound is exactly what a link exists to
            // prevent, and the pieces are the ones that must move together
            // afterwards.
            link: self.link,
            settings: self
                .settings
                .clone()
                .recut(head, duration, keeps_entrance, keeps_exit),
        }
    }

    /// This clip after an edit that keeps both of its own edges but changes how
    /// long it lasts — a speed change, a shorter title, a trim of one end.
    ///
    /// The clip still owns frame zero and its last frame, so its transitions and
    /// fades stay; they are only shortened when the clip no longer has room for
    /// them. Use this instead of passing the old settings through verbatim: a
    /// verbatim copy is what made a legal speed change fail validation once the
    /// shorter clip could not fit a keyframe or a transition its source had.
    pub(super) fn reflowed(&self, duration: RationalTime, content: ClipContent) -> Self {
        self.recut(RationalTime::ZERO, duration, content, true, true)
    }
}

/// One track's clips before and after a move that touched more than one track.
///
/// A linked move changes several tracks at once, and a history entry must be
/// exactly ONE change (`ChangeSet::stage_history_change` refuses a set of two),
/// so the several tracks travel together in one value instead of being recorded
/// as separate moves that undo would have to be pressed twice to reverse.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TimelineTrackClipsChange {
    pub track_id: TrackId,
    pub before: Vec<TimelineClipState>,
    pub after: Vec<TimelineClipState>,
}

/// Schema-v1 media-only timeline page retained for the existing Flutter bridge.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LegacyTimelineClipState {
    pub clip_id: ClipId,
    pub media_id: MediaId,
    pub timeline_start: RationalTime,
    pub source_range: TimeRange,
}

impl LegacyTimelineClipState {
    pub(super) fn from_media_clip(clip: &TimelineClip) -> Option<Self> {
        Some(Self {
            clip_id: clip.id(),
            media_id: clip.media_id()?,
            timeline_start: clip.timeline_start(),
            source_range: clip.source_range()?,
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TimelineMarkerState {
    pub marker_id: MarkerId,
    pub timeline_time: RationalTime,
    pub label: String,
}

impl From<&TimelineMarker> for TimelineMarkerState {
    fn from(marker: &TimelineMarker) -> Self {
        Self {
            marker_id: marker.id(),
            timeline_time: marker.timeline_time(),
            label: marker.label().to_owned(),
        }
    }
}

impl TimelineMarkerState {
    pub(super) fn into_domain(self) -> TimelineMarker {
        TimelineMarker::from_parts_for_command(self.marker_id, self.timeline_time, self.label)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TimelineTrimEdge {
    Start,
    End,
}

/// One held shader, in the shape a change set can carry.
///
/// A change set is BOTH a description for a client and the thing undo replays, so it
/// holds the source as well as the name: a shader IS its source, and a row carrying
/// only a name would leave undo unable to restore one that was edited.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShaderRow {
    pub id: crate::ShaderId,
    pub name: String,
    pub source: String,
}

impl ShaderRow {
    pub(crate) fn of(shader: &crate::HeldShader) -> Self {
        Self {
            id: shader.id(),
            name: shader.name().to_owned(),
            source: shader.source().to_owned(),
        }
    }

    /// The domain shader this row describes, or `None` when the row is not one.
    ///
    /// Runs the same constructor a load does, so a row from a newer build cannot
    /// restore a shader this build would refuse to open.
    pub(crate) fn into_domain(self) -> Option<crate::HeldShader> {
        crate::HeldShader::new(self.id, self.name, self.source)
    }
}

/// One held sequence, in the shape a change set can carry.
///
/// A change set is BOTH a description for a client and the thing undo replays, so it
/// has to hold enough to rebuild the state it replaced — a list of names would let a
/// client redraw a picker and would leave undo unable to restore a deleted sequence.
/// It is therefore the DURABLE shape of the sequence, which is serialisable and
/// describes the same thing, rather than the domain value, whose timeline is not.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SequenceRow {
    pub id: crate::SequenceId,
    pub name: String,
    /// The sequence's own tracks, markers and camera settings, in the same shape the
    /// project file uses. Carried whole because a change set that described a
    /// sequence without its contents would be a description nothing could replay.
    pub timeline: serde_json::Value,
}

impl SequenceRow {
    pub(crate) fn of(sequence: &crate::HeldSequence) -> Self {
        Self {
            id: sequence.id(),
            name: sequence.name().to_owned(),
            timeline: serde_json::to_value(crate::project_document::durable_sequence(sequence))
                .expect("a held sequence has a durable shape"),
        }
    }

    /// The domain sequence this row describes.
    ///
    /// `None` when the row's timeline cannot be read as one, which is what a change
    /// set from a newer build would look like: refusing here is the same answer the
    /// project reader gives a file it cannot hold.
    pub(crate) fn into_domain(self) -> Option<crate::HeldSequence> {
        let durable: crate::project_document::HeldSequenceV1 =
            serde_json::from_value(self.timeline).ok()?;
        crate::project_document::sequence_from_durable(durable).ok()
    }
}

/// One canonical project-state delta produced by a command or transaction.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[serde(deny_unknown_fields)]
// A clip state now carries its own audio settings, which makes the split
// variant the largest. Boxing the payload would allocate on every history
// clone and on every program build, so the inline size stays.
#[expect(
    clippy::large_enum_variant,
    reason = "a clip state carries its audio settings; boxing allocates on every history clone"
)]
pub enum ProjectChange {
    ProjectName {
        before: String,
        after: String,
    },
    TimelineSequenceFrameRateChanged {
        before: Option<RationalRate>,
        after: Option<RationalRate>,
    },
    TimelineSequenceCanvasChanged {
        before: Option<SequenceCanvas>,
        after: Option<SequenceCanvas>,
    },
    /// The held-shader registry changed: which shaders exist, their names and sources.
    ///
    /// The rows carry the SOURCE as well, unlike a sequence row, because a shader IS its
    /// source: a row that described only a name would be a description no undo could
    /// replay.
    ShadersChanged {
        before: Vec<ShaderRow>,
        after: Vec<ShaderRow>,
    },
    /// The held-sequence registry changed: which sequences exist, and their names.
    ///
    /// The ROWS, not the sequences: a change set travels through a history entry and
    /// is serialisable, while a sequence carries a whole `ProjectTimeline` that is
    /// not. What a client needs from this change is the list it can offer — an id and
    /// a name — and what undo needs is the registry it replaced, which the history
    /// entry holds beside this description rather than inside it.
    TimelineSequencesChanged {
        before: Vec<SequenceRow>,
        after: Vec<SequenceRow>,
    },
    TimelineShutterChanged {
        before: crate::ShutterInterval,
        after: crate::ShutterInterval,
    },
    /// The project-level generated-video settings changed.
    ProjectAiGenerationChanged {
        before: Option<crate::AiVideoGenerationSettings>,
        after: Option<crate::AiVideoGenerationSettings>,
    },
    /// The portable agent context, authoring source bundle or Assistant
    /// session archive changed. `scope` names which surface caused the edit.
    PortableDataChanged {
        scope: String,
        summary: String,
    },
    TimelineMasterChanged {
        before: crate::MasterBus,
        after: crate::MasterBus,
    },
    /// The project's named audio channels, replaced as a whole.
    ///
    /// One change rather than add/remove/rename because a bus set is one mixer
    /// decision — a group and the tracks it holds are edited together, and an undo
    /// that restored a removed bus but not the track reassignments would leave the
    /// file naming a bus that is not there.
    TimelineBusesChanged {
        before: Vec<crate::AudioBus>,
        after: Vec<crate::AudioBus>,
    },
    MediaAdded {
        item: MediaItem,
        index: usize,
    },
    MediaRemoved {
        item: MediaItem,
        index: usize,
    },
    MediaRelinked {
        before: MediaItem,
        after: MediaItem,
        index: usize,
    },
    TimelineTrackAdded {
        track_id: TrackId,
        track_kind: TrackKind,
        track_state: TrackState,
        index: usize,
    },
    /// One track changed position in the track list.
    TimelineTrackMoved {
        track_id: TrackId,
        from_index: usize,
        to_index: usize,
    },
    TimelineTrackRemoved {
        track_id: TrackId,
        track_kind: TrackKind,
        track_state: TrackState,
        index: usize,
    },
    TimelineCaptionTrackAdded {
        track_id: TrackId,
        index: usize,
        clips: Vec<TimelineClipState>,
    },
    TimelineCaptionTrackRemoved {
        track_id: TrackId,
        index: usize,
        clips: Vec<TimelineClipState>,
    },
    TimelineTrackStateChanged {
        track_id: TrackId,
        before: TrackState,
        after: TrackState,
    },
    TimelineClipInserted {
        track_id: TrackId,
        index: usize,
        clip: TimelineClipState,
    },
    TimelineClipDeleted {
        track_id: TrackId,
        index: usize,
        clip: TimelineClipState,
    },
    TimelineClipMoved {
        from_track_id: TrackId,
        from_index: usize,
        to_track_id: TrackId,
        to_index: usize,
        before: TimelineClipState,
        after: TimelineClipState,
    },
    TimelineClipUpdated {
        track_id: TrackId,
        index: usize,
        before: TimelineClipState,
        after: TimelineClipState,
    },
    TimelineClipTrimmed {
        track_id: TrackId,
        index: usize,
        before: TimelineClipState,
        after: TimelineClipState,
    },
    TimelineClipSplit {
        track_id: TrackId,
        index: usize,
        before: TimelineClipState,
        left_after: TimelineClipState,
        right_after: TimelineClipState,
    },
    TimelineClipRippleDeleted {
        track_id: TrackId,
        index: usize,
        deleted_clip: TimelineClipState,
        shifted_count: usize,
        shift_duration: RationalTime,
    },
    /// One slide moved a clip in time and adjusted the clips either side of it.
    TimelineClipsSlid {
        track_id: TrackId,
        before: Vec<TimelineClipState>,
        after: Vec<TimelineClipState>,
    },
    /// One roll moved the boundary between two adjacent clips on one track.
    TimelineClipsRolled {
        track_id: TrackId,
        before: Vec<TimelineClipState>,
        after: Vec<TimelineClipState>,
    },
    /// One command linked or unlinked the named clips.
    ///
    /// Whole tracks rather than a set of clip ids because undo must restore the
    /// list a track had, and a group is edited across tracks.
    TimelineClipsLinkChanged {
        tracks: Vec<TimelineTrackClipsChange>,
    },
    /// One move carried every clip linked to the one that was dragged.
    ///
    /// Present only when the moved clip belongs to a link group, because an
    /// unlinked move is `TimelineClipMoved` and a reader that treats the two
    /// alike would report one drag as two different kinds of edit.
    TimelineClipsLinkedMoved {
        tracks: Vec<TimelineTrackClipsChange>,
    },
    /// One command deleted a clip that belonged to a link group.
    ///
    /// Carries every track that held a member, not only the one the clip was on,
    /// because deleting a member can change the OTHERS: a group left with a
    /// single clip is a group of one, which the file refuses to read, so the
    /// survivor is unlinked in the same gesture. One change means one undo puts
    /// the clip back AND re-forms the group.
    TimelineClipDeletedFromGroup {
        tracks: Vec<TimelineTrackClipsChange>,
    },
    /// One trim reached a clip that belongs to a link group.
    ///
    /// Carries every track holding a member because a link says the clips are one
    /// take: shortening only the picture leaves its sound running past it. One
    /// change means one undo puts every member back.
    TimelineClipsLinkedTrimmed {
        tracks: Vec<TimelineTrackClipsChange>,
    },
    /// The same gesture with the gap closed on the clip's own track.
    ///
    /// A separate kind rather than a flag on the one above, because the two are
    /// different edits to a person reading the change: one leaves a hole and one
    /// closes it. It shares the whole-track staging arm, so undo still restores
    /// every member of the group in one step.
    TimelineClipRippleDeletedFromGroup {
        tracks: Vec<TimelineTrackClipsChange>,
    },
    /// One ripple trim changed one clip and shifted every later clip on its track.
    ///
    /// Like `TimelineClipsOverwritten` this carries the whole track because a
    /// history entry is exactly one change and the ripple moves more than one clip.
    TimelineClipsRippleTrimmed {
        track_id: TrackId,
        before: Vec<TimelineClipState>,
        after: Vec<TimelineClipState>,
    },
    /// One overwrite insert replaced a whole range on one track.
    ///
    /// This is the only change an overwrite records, because a history entry must
    /// be exactly one change (`ChangeSet::stage_history_change`) and undo has to
    /// put back removed, trimmed and split clips in a single step. `before` and
    /// `after` are the complete clip lists of the affected track, so the staged
    /// history change is a whole-track replacement in both directions.
    TimelineClipsOverwritten {
        track_id: TrackId,
        before: Vec<TimelineClipState>,
        after: Vec<TimelineClipState>,
    },
    TimelineMarkerAdded {
        marker: TimelineMarkerState,
        index: usize,
    },
    TimelineMarkerDeleted {
        marker: TimelineMarkerState,
        index: usize,
    },
    TimelineMarkerMoved {
        marker_id: MarkerId,
        label: String,
        from_time: RationalTime,
        from_index: usize,
        to_time: RationalTime,
        to_index: usize,
    },
    TimelineMarkerRenamed {
        marker_id: MarkerId,
        time: RationalTime,
        before_label: String,
        after_label: String,
    },
}

/// Net canonical content changes produced by one transaction.
///
/// A ChangeSet is a result description, not a mutation request.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChangeSet {
    pub(super) changes: Vec<ProjectChange>,
    #[serde(skip)]
    pub(super) ripple_history_guard: Option<RippleHistoryGuard>,
    #[serde(skip)]
    pub(super) portable_history: Option<PortableHistoryDelta>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct PortableHistoryState {
    pub(super) agent_context: Option<crate::ProjectAgentContext>,
    pub(super) authoring_bundle: Option<crate::AuthoringBundle>,
    pub(super) assistant_sessions: Vec<crate::ProjectAssistantSession>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct PortableHistoryDelta {
    pub(super) before: PortableHistoryState,
    pub(super) after: PortableHistoryState,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct RippleHistoryGuard {
    pub(super) before_fingerprint: u64,
    pub(super) after_fingerprint: u64,
}

impl ChangeSet {
    /// Returns the transaction's normalized canonical changes.
    pub fn changes(&self) -> &[ProjectChange] {
        &self.changes
    }

    pub fn is_empty(&self) -> bool {
        self.changes.is_empty()
    }

    pub(super) fn project_name(before: &str, after: &str) -> Self {
        if before == after {
            Self::default()
        } else {
            Self {
                changes: vec![ProjectChange::ProjectName {
                    before: before.to_owned(),
                    after: after.to_owned(),
                }],
                ripple_history_guard: None,
                portable_history: None,
            }
        }
    }

    pub(super) fn timeline_sequence_frame_rate_changed(
        before: Option<RationalRate>,
        after: Option<RationalRate>,
    ) -> Result<Self, OperationError> {
        if before == after {
            return Ok(Self::default());
        }
        Self::try_single(ProjectChange::TimelineSequenceFrameRateChanged { before, after })
    }

    pub(super) fn timeline_sequence_canvas_changed(
        before: Option<SequenceCanvas>,
        after: Option<SequenceCanvas>,
    ) -> Result<Self, OperationError> {
        if before == after {
            return Ok(Self::default());
        }
        Self::try_single(ProjectChange::TimelineSequenceCanvasChanged { before, after })
    }

    pub(super) fn shaders_changed(
        before: Vec<ShaderRow>,
        after: Vec<ShaderRow>,
    ) -> Result<Self, OperationError> {
        if before == after {
            return Ok(Self::default());
        }
        Self::try_single(ProjectChange::ShadersChanged { before, after })
    }

    pub(super) fn timeline_sequences_changed(
        before: Vec<SequenceRow>,
        after: Vec<SequenceRow>,
    ) -> Result<Self, OperationError> {
        if before == after {
            return Ok(Self::default());
        }
        Self::try_single(ProjectChange::TimelineSequencesChanged { before, after })
    }

    pub(super) fn timeline_shutter_changed(
        before: crate::ShutterInterval,
        after: crate::ShutterInterval,
    ) -> Result<Self, OperationError> {
        if before == after {
            return Ok(Self::default());
        }
        Self::try_single(ProjectChange::TimelineShutterChanged { before, after })
    }

    pub(super) fn project_ai_generation_changed(
        before: Option<crate::AiVideoGenerationSettings>,
        after: Option<crate::AiVideoGenerationSettings>,
    ) -> Result<Self, OperationError> {
        if before == after {
            return Ok(Self::default());
        }
        Self::try_single(ProjectChange::ProjectAiGenerationChanged { before, after })
    }

    pub(super) fn portable_data_changed(
        scope: &str,
        summary: String,
        before: PortableHistoryState,
        after: PortableHistoryState,
    ) -> Result<Self, OperationError> {
        if before == after {
            return Ok(Self::default());
        }
        let mut change_set = Self::try_single(ProjectChange::PortableDataChanged {
            scope: scope.to_owned(),
            summary,
        })?;
        change_set.portable_history = Some(PortableHistoryDelta { before, after });
        Ok(change_set)
    }

    pub(super) fn portable_changed_summary(scope: &str, summary: &str) -> Self {
        Self {
            changes: vec![ProjectChange::PortableDataChanged {
                scope: scope.to_owned(),
                summary: summary.to_owned(),
            }],
            ripple_history_guard: None,
            portable_history: None,
        }
    }

    pub(super) fn timeline_buses_changed(
        before: Vec<crate::AudioBus>,
        after: Vec<crate::AudioBus>,
    ) -> Result<Self, OperationError> {
        if before == after {
            return Ok(Self::default());
        }
        Self::try_single(ProjectChange::TimelineBusesChanged { before, after })
    }

    pub(super) fn timeline_master_changed(
        before: crate::MasterBus,
        after: crate::MasterBus,
    ) -> Result<Self, OperationError> {
        if before == after {
            return Ok(Self::default());
        }
        Self::try_single(ProjectChange::TimelineMasterChanged { before, after })
    }

    pub(super) fn stage_history_change(
        &self,
        project: &ProjectDocument,
        reverse: bool,
    ) -> Result<(StagedHistoryChange, Self), OperationError> {
        let [change] = self.changes.as_slice() else {
            return Err(OperationError::new(OperationErrorCode::HistoryConflict));
        };

        match change {
            ProjectChange::ProjectName { before, after } => {
                let (expected, target) = if reverse {
                    (after, before)
                } else {
                    (before, after)
                };
                if project.name() != expected {
                    return Err(OperationError::new(OperationErrorCode::HistoryConflict));
                }
                Ok((
                    StagedHistoryChange::Rename(target.clone()),
                    Self::project_name(project.name(), target),
                ))
            }
            ProjectChange::TimelineSequenceFrameRateChanged { before, after } => {
                let (expected, target) = if reverse {
                    (*after, *before)
                } else {
                    (*before, *after)
                };
                let current = project.timeline().sequence_frame_rate();
                if current != expected {
                    return Err(OperationError::new(OperationErrorCode::HistoryConflict));
                }
                Ok((
                    StagedHistoryChange::SetSequenceFrameRate(target),
                    Self::timeline_sequence_frame_rate_changed(current, target)?,
                ))
            }
            ProjectChange::TimelineSequenceCanvasChanged { before, after } => {
                let (expected, target) = if reverse {
                    (*after, *before)
                } else {
                    (*before, *after)
                };
                let current = project.timeline().sequence_canvas();
                if current != expected {
                    return Err(OperationError::new(OperationErrorCode::HistoryConflict));
                }
                Ok((
                    StagedHistoryChange::SetSequenceCanvas(target),
                    Self::timeline_sequence_canvas_changed(current, target)?,
                ))
            }
            ProjectChange::ShadersChanged { before, after } => {
                let (expected, from_rows, to_rows) = if reverse {
                    (after.clone(), after.clone(), before.clone())
                } else {
                    (before.clone(), before.clone(), after.clone())
                };
                let current = project
                    .shaders()
                    .iter()
                    .map(ShaderRow::of)
                    .collect::<Vec<_>>();
                if current != expected {
                    return Err(OperationError::new(OperationErrorCode::HistoryConflict));
                }
                let mut target = Vec::with_capacity(to_rows.len());
                for row in to_rows.clone() {
                    let shader = row
                        .into_domain()
                        .ok_or_else(|| OperationError::new(OperationErrorCode::HistoryConflict))?;
                    target.push(shader);
                }
                Ok((
                    StagedHistoryChange::SetShaders(target),
                    Self::shaders_changed(from_rows, to_rows)?,
                ))
            }
            ProjectChange::TimelineSequencesChanged { before, after } => {
                let (expected, from_rows, to_rows) = if reverse {
                    (after.clone(), after.clone(), before.clone())
                } else {
                    (before.clone(), before.clone(), after.clone())
                };
                let current = project
                    .sequences()
                    .iter()
                    .map(SequenceRow::of)
                    .collect::<Vec<_>>();
                if current != expected {
                    return Err(OperationError::new(OperationErrorCode::HistoryConflict));
                }
                let mut target = Vec::with_capacity(to_rows.len());
                for row in to_rows.clone() {
                    // The row carries the sequence, so undo can restore one the
                    // project no longer holds — which is the whole point of undoing a
                    // creation.
                    let sequence = row
                        .into_domain()
                        .ok_or_else(|| OperationError::new(OperationErrorCode::HistoryConflict))?;
                    target.push(sequence);
                }
                Ok((
                    StagedHistoryChange::SetSequences(target),
                    Self::timeline_sequences_changed(from_rows, to_rows)?,
                ))
            }
            ProjectChange::TimelineShutterChanged { before, after } => {
                let (expected, target) = if reverse {
                    (*after, *before)
                } else {
                    (*before, *after)
                };
                let current = project.timeline().shutter();
                if current != expected {
                    return Err(OperationError::new(OperationErrorCode::HistoryConflict));
                }
                Ok((
                    StagedHistoryChange::SetShutter(target),
                    Self::timeline_shutter_changed(current, target)?,
                ))
            }
            ProjectChange::ProjectAiGenerationChanged { before, after } => {
                let (expected, target) = if reverse {
                    (*after, *before)
                } else {
                    (*before, *after)
                };
                let current = project.ai_generation_settings();
                if current != expected {
                    return Err(OperationError::new(OperationErrorCode::HistoryConflict));
                }
                Ok((
                    StagedHistoryChange::SetAiGeneration(target),
                    Self::project_ai_generation_changed(current, target)?,
                ))
            }
            ProjectChange::PortableDataChanged { scope, summary } => {
                let delta = self
                    .portable_history
                    .as_ref()
                    .ok_or_else(|| OperationError::new(OperationErrorCode::HistoryConflict))?;
                let (expected, target) = if reverse {
                    (&delta.after, &delta.before)
                } else {
                    (&delta.before, &delta.after)
                };
                let current = PortableHistoryState {
                    agent_context: project.agent_context().cloned(),
                    authoring_bundle: project.authoring_bundle().cloned(),
                    assistant_sessions: project.assistant_sessions().to_vec(),
                };
                if &current != expected {
                    return Err(OperationError::new(OperationErrorCode::HistoryConflict));
                }
                Ok((
                    StagedHistoryChange::SetPortableState(target.clone()),
                    Self::portable_changed_summary(scope, summary),
                ))
            }
            ProjectChange::TimelineBusesChanged { before, after } => {
                let (expected, target) = if reverse {
                    (after.clone(), before.clone())
                } else {
                    (before.clone(), after.clone())
                };
                if project.timeline().buses() != expected.as_slice() {
                    return Err(OperationError::new(OperationErrorCode::HistoryConflict));
                }
                Ok((
                    StagedHistoryChange::SetBuses(target.clone()),
                    Self::timeline_buses_changed(project.timeline().buses().to_vec(), target)?,
                ))
            }
            ProjectChange::TimelineMasterChanged { before, after } => {
                let (expected, target) = if reverse {
                    (after.clone(), before.clone())
                } else {
                    (before.clone(), after.clone())
                };
                let current = project.timeline().master();
                if *current != expected {
                    return Err(OperationError::new(OperationErrorCode::HistoryConflict));
                }
                Ok((
                    StagedHistoryChange::SetMaster(target.clone()),
                    Self::timeline_master_changed(current.clone(), target)?,
                ))
            }
            ProjectChange::MediaAdded { item, index } => {
                if reverse {
                    ensure_media_matches_at(project, *index, item)?;
                    Ok((
                        StagedHistoryChange::RemoveMedia { index: *index },
                        Self::media_removed(item.clone(), *index),
                    ))
                } else {
                    ensure_media_insertable(project, *index, item)?;
                    Ok((
                        StagedHistoryChange::InsertMedia {
                            item: item.clone(),
                            index: *index,
                        },
                        Self::media_added(item.clone(), *index),
                    ))
                }
            }
            ProjectChange::MediaRemoved { item, index } => {
                if reverse {
                    ensure_media_insertable(project, *index, item)?;
                    Ok((
                        StagedHistoryChange::InsertMedia {
                            item: item.clone(),
                            index: *index,
                        },
                        Self::media_added(item.clone(), *index),
                    ))
                } else {
                    ensure_media_matches_at(project, *index, item)?;
                    Ok((
                        StagedHistoryChange::RemoveMedia { index: *index },
                        Self::media_removed(item.clone(), *index),
                    ))
                }
            }
            ProjectChange::MediaRelinked {
                before,
                after,
                index,
            } => {
                let (expected, target) = if reverse {
                    (after, before)
                } else {
                    (before, after)
                };
                ensure_media_matches_at(project, *index, expected)?;
                if project
                    .media_items()
                    .iter()
                    .enumerate()
                    .any(|(candidate_index, item)| {
                        candidate_index != *index && item.source() == target.source()
                    })
                    || project
                        .timeline()
                        .validate_replacing_media(project.media_items(), target)
                        .is_err()
                {
                    return Err(OperationError::new(OperationErrorCode::HistoryConflict));
                }
                Ok((
                    StagedHistoryChange::ReplaceMedia {
                        item: target.clone(),
                        index: *index,
                    },
                    Self::media_relinked(expected.clone(), target.clone(), *index)?,
                ))
            }
            ProjectChange::TimelineTrackAdded {
                track_id,
                track_kind,
                track_state,
                index,
            } => stage_track_history_change(
                project,
                *track_id,
                *track_kind,
                track_state.clone(),
                *index,
                reverse,
                true,
            ),
            ProjectChange::TimelineTrackMoved {
                track_id,
                from_index,
                to_index,
            } => {
                // A move is its own inverse, so the effect applied depends only on
                // the direction: undoing it moves the track back from where the
                // change left it. The change pushed onto the opposite stack is the
                // pair as recorded, because after either direction the track sits at
                // the position that pair's next application starts from.
                let index =
                    find_timeline_track_index(project, *track_id).ok_or_else(history_conflict)?;
                let (expected_start, staged_from, staged_to) = if reverse {
                    (*to_index, *to_index, *from_index)
                } else {
                    (*from_index, *from_index, *to_index)
                };
                if index != expected_start {
                    return Err(history_conflict());
                }
                Ok((
                    StagedHistoryChange::MoveTimelineTrack {
                        from_index: staged_from,
                        to_index: staged_to,
                    },
                    Self::try_single(ProjectChange::TimelineTrackMoved {
                        track_id: *track_id,
                        from_index: *from_index,
                        to_index: *to_index,
                    })?,
                ))
            }
            ProjectChange::TimelineTrackRemoved {
                track_id,
                track_kind,
                track_state,
                index,
            } => stage_track_history_change(
                project,
                *track_id,
                *track_kind,
                track_state.clone(),
                *index,
                reverse,
                false,
            ),
            ProjectChange::TimelineCaptionTrackAdded {
                track_id,
                index,
                clips,
            } => {
                stage_caption_track_history_change(project, *track_id, *index, clips, reverse, true)
            }
            ProjectChange::TimelineCaptionTrackRemoved {
                track_id,
                index,
                clips,
            } => stage_caption_track_history_change(
                project, *track_id, *index, clips, reverse, false,
            ),
            ProjectChange::TimelineTrackStateChanged {
                track_id,
                before,
                after,
            } => stage_track_state_history_change(
                project,
                *track_id,
                before.clone(),
                after.clone(),
                reverse,
            ),
            ProjectChange::TimelineClipInserted {
                track_id,
                index,
                clip,
            } => stage_clip_history_change(project, *track_id, *index, clip, reverse, true),
            ProjectChange::TimelineClipDeleted {
                track_id,
                index,
                clip,
            } => stage_clip_history_change(project, *track_id, *index, clip, reverse, false),
            ProjectChange::TimelineClipMoved {
                from_track_id,
                from_index,
                to_track_id,
                to_index,
                before,
                after,
            } => stage_clip_move_history_change(
                project,
                (*from_track_id, *from_index),
                (*to_track_id, *to_index),
                before,
                after,
                reverse,
            ),
            ProjectChange::TimelineClipUpdated {
                track_id,
                index,
                before,
                after,
            } => {
                stage_clip_update_history_change(project, *track_id, *index, before, after, reverse)
            }
            ProjectChange::TimelineClipTrimmed {
                track_id,
                index,
                before,
                after,
            } => stage_clip_trim_history_change(project, *track_id, *index, before, after, reverse),
            ProjectChange::TimelineClipSplit {
                track_id,
                index,
                before,
                left_after,
                right_after,
            } => stage_clip_split_history_change(
                project,
                *track_id,
                *index,
                before,
                left_after,
                right_after,
                reverse,
            ),
            ProjectChange::TimelineClipsSlid {
                track_id,
                before,
                after,
            }
            | ProjectChange::TimelineClipsRolled {
                track_id,
                before,
                after,
            }
            | ProjectChange::TimelineClipsRippleTrimmed {
                track_id,
                before,
                after,
            }
            | ProjectChange::TimelineClipsOverwritten {
                track_id,
                before,
                after,
            } => {
                let track_index =
                    find_timeline_track_index(project, *track_id).ok_or_else(history_conflict)?;
                let (expected, target) = if reverse {
                    (after, before)
                } else {
                    (before, after)
                };
                let current = track_states(project, track_index)?;
                if current != *expected {
                    return Err(history_conflict());
                }
                let clips = states_into_domain(target.clone())?;
                validate_track_states(
                    project,
                    project.timeline().tracks()[track_index].kind(),
                    target,
                )
                .map_err(|_| history_conflict())?;
                Ok((
                    StagedHistoryChange::ReplaceTimelineTrack { track_index, clips },
                    Self::try_single(ProjectChange::TimelineClipsOverwritten {
                        track_id: *track_id,
                        before: target.clone(),
                        after: expected.clone(),
                    })?,
                ))
            }
            ProjectChange::TimelineClipsLinkChanged { tracks }
            | ProjectChange::TimelineClipsLinkedMoved { tracks }
            | ProjectChange::TimelineClipDeletedFromGroup { tracks }
            | ProjectChange::TimelineClipRippleDeletedFromGroup { tracks }
            | ProjectChange::TimelineClipsLinkedTrimmed { tracks } => {
                // Each track is checked as a WHOLE before any of it is
                // staged: a linked move either lands on every track or on none,
                // and a half-staged gesture would leave a picture beside the
                // sound it no longer matches.
                let mut staged = Vec::new();
                staged
                    .try_reserve(tracks.len())
                    .map_err(|_| OperationError::new(OperationErrorCode::HistoryStorageFailure))?;
                for track in tracks {
                    let track_index = find_timeline_track_index(project, track.track_id)
                        .ok_or_else(history_conflict)?;
                    let (expected, target) = if reverse {
                        (&track.after, &track.before)
                    } else {
                        (&track.before, &track.after)
                    };
                    if track_states(project, track_index)? != *expected {
                        return Err(history_conflict());
                    }
                    validate_track_states(
                        project,
                        project.timeline().tracks()[track_index].kind(),
                        target,
                    )
                    .map_err(|_| history_conflict())?;
                    staged.push((track_index, states_into_domain(target.clone())?));
                }
                Ok((
                    StagedHistoryChange::ReplaceTimelineTracks { tracks: staged },
                    Self::try_single(change.clone())?,
                ))
            }
            ProjectChange::TimelineClipRippleDeleted {
                track_id,
                index,
                deleted_clip,
                shifted_count,
                shift_duration,
            } => stage_clip_ripple_history_change(
                project,
                *track_id,
                *index,
                deleted_clip,
                *shifted_count,
                *shift_duration,
                reverse,
                self.ripple_history_guard,
            ),
            ProjectChange::TimelineMarkerAdded { marker, index } => {
                stage_marker_history_change(project, marker, *index, reverse, true)
            }
            ProjectChange::TimelineMarkerDeleted { marker, index } => {
                stage_marker_history_change(project, marker, *index, reverse, false)
            }
            ProjectChange::TimelineMarkerMoved {
                marker_id,
                label,
                from_time,
                from_index,
                to_time,
                to_index,
            } => stage_marker_move_history_change(
                project,
                *marker_id,
                label,
                (*from_time, *from_index),
                (*to_time, *to_index),
                reverse,
            ),
            ProjectChange::TimelineMarkerRenamed {
                marker_id,
                time,
                before_label,
                after_label,
            } => stage_marker_rename_history_change(
                project,
                *marker_id,
                *time,
                before_label,
                after_label,
                reverse,
            ),
        }
    }

    pub(super) fn try_single(change: ProjectChange) -> Result<Self, OperationError> {
        let mut changes = Vec::new();
        changes
            .try_reserve(1)
            .map_err(|_| OperationError::new(OperationErrorCode::HistoryStorageFailure))?;
        changes.push(change);
        Ok(Self {
            changes,
            ripple_history_guard: None,
            portable_history: None,
        })
    }

    pub(super) fn media_added(item: MediaItem, index: usize) -> Self {
        Self {
            changes: vec![ProjectChange::MediaAdded { item, index }],
            ripple_history_guard: None,
            portable_history: None,
        }
    }

    pub(super) fn media_removed(item: MediaItem, index: usize) -> Self {
        Self {
            changes: vec![ProjectChange::MediaRemoved { item, index }],
            ripple_history_guard: None,
            portable_history: None,
        }
    }

    pub(super) fn media_relinked(
        before: MediaItem,
        after: MediaItem,
        index: usize,
    ) -> Result<Self, OperationError> {
        if before.id() != after.id() {
            return Err(OperationError::new(OperationErrorCode::InvalidArguments));
        }
        Self::try_single(ProjectChange::MediaRelinked {
            before,
            after,
            index,
        })
    }
}

pub(super) enum StagedHistoryChange {
    Rename(String),
    SetSequenceFrameRate(Option<RationalRate>),
    SetSequenceCanvas(Option<SequenceCanvas>),
    SetShutter(crate::ShutterInterval),
    SetAiGeneration(Option<crate::AiVideoGenerationSettings>),
    SetPortableState(PortableHistoryState),
    SetMaster(crate::MasterBus),
    SetBuses(Vec<crate::AudioBus>),
    SetSequences(Vec<crate::HeldSequence>),
    SetShaders(Vec<crate::HeldShader>),
    InsertMedia {
        item: MediaItem,
        index: usize,
    },
    RemoveMedia {
        index: usize,
    },
    ReplaceMedia {
        item: MediaItem,
        index: usize,
    },
    InsertTimelineTrack {
        track_id: TrackId,
        kind: TrackKind,
        state: TrackState,
        index: usize,
    },
    InsertCaptionTrack {
        track: TimelineTrack,
        index: usize,
    },
    RemoveTimelineTrack {
        index: usize,
    },
    /// Tracks keep their contents and their ids; only the order changes.
    MoveTimelineTrack {
        from_index: usize,
        to_index: usize,
    },
    SetTimelineTrackState {
        track_index: usize,
        state: TrackState,
    },
    InsertTimelineClip {
        track_index: usize,
        index: usize,
        clip: TimelineClipState,
    },
    RemoveTimelineClip {
        track_index: usize,
        index: usize,
    },
    MoveTimelineClip {
        from_track_index: usize,
        from_index: usize,
        to_track_index: usize,
        to_index: usize,
        to_timeline_start: RationalTime,
    },
    ReplaceTimelineClip {
        track_index: usize,
        index: usize,
        clip: TimelineClipState,
    },
    ReplaceTimelineTrack {
        track_index: usize,
        clips: Vec<TimelineClip>,
    },
    /// Several whole tracks at once, for the one change a linked move is.
    ReplaceTimelineTracks {
        tracks: Vec<(usize, Vec<TimelineClip>)>,
    },
    InsertTimelineMarker {
        index: usize,
        marker: TimelineMarkerState,
    },
    RemoveTimelineMarker {
        index: usize,
    },
    MoveTimelineMarker {
        from_index: usize,
        to_index: usize,
        to_time: RationalTime,
    },
    RenameTimelineMarker {
        index: usize,
        label: String,
    },
}

/// Result of applying one command to a project session.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommandResult {
    pub command_id: String,
    pub schema_version: u64,
    pub project_id: ProjectId,
    pub project_instance_id: ProjectInstanceId,
    pub before_revision: ProjectRevision,
    pub after_revision: ProjectRevision,
    pub changed: bool,
    pub change_set: ChangeSet,
}

/// Result of applying one transaction.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TransactionResult {
    pub schema_version: u64,
    pub project_id: ProjectId,
    pub project_instance_id: ProjectInstanceId,
    pub before_revision: ProjectRevision,
    pub after_revision: ProjectRevision,
    pub changed: bool,
    pub command_count: usize,
    pub change_set: ChangeSet,
}

/// Canonical and runtime identity values returned by project.summary.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectSummary {
    pub project_id: ProjectId,
    pub project_instance_id: ProjectInstanceId,
    pub project_revision: ProjectRevision,
    pub name: String,
}

/// Result of a project query. The summary is a read-only snapshot of current state.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QueryResult {
    pub query_id: String,
    pub schema_version: u64,
    #[serde(flatten)]
    pub summary: ProjectSummary,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_page: Option<Box<MediaListPage>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_item: Option<Box<MediaItem>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeline_tracks: Option<Vec<TimelineTrackSummary>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeline_tracks_v2: Option<Vec<TimelineTrackSummaryV2>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeline_clip_page: Option<Box<TimelineClipPage>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeline_clip_page_v2: Option<Box<TimelineClipPageV2>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeline_snap: Option<Box<TimelineSnapResult>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeline_marker_page: Option<Box<TimelineMarkerPage>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeline_sequence_settings: Option<Box<TimelineSequenceSettings>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_ai_generation: Option<Box<crate::AiGenerationState>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub portable: Option<Box<PortableQueryResult>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_sequences: Option<Vec<SequenceSummary>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sequence_timeline: Option<Box<SequenceTimelineView>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_shaders: Option<Vec<ShaderSummary>>,
    /// File-backed status for `project.summary` (filled by the file session only):
    /// the disk revision, the recovery sidecar's state and whether a salvage copy
    /// of blocked edits exists. Absent for an in-memory session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saved_revision: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disk_revision: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery_status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub salvage_available: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeline_problems: Option<Box<TimelineProblems>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeline_clip: Option<Box<TimelineClipView>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_validate: Option<Box<ProjectValidateResult>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeline_overview: Option<Box<TimelineOverview>>,
}

/// Portable project context, authoring bundle, source and session query answers.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PortableQueryResult {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_context: Option<crate::ProjectAgentContext>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_in_sync: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bundle: Option<crate::AuthoringBundleSummary>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub authoring_source: Option<crate::AuthoringSourceContent>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assistant_sessions: Option<AssistantSessionsView>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bundle_verification: Option<crate::BundleVerification>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AssistantSessionSummaryView {
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<u64>,
    pub entry_count: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub open_items: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub related_media_ids: Vec<MediaId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub related_source_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub related_clip_ids: Vec<ClipId>,
}

impl From<&crate::ProjectAssistantSession> for AssistantSessionSummaryView {
    fn from(session: &crate::ProjectAssistantSession) -> Self {
        Self {
            id: session.id.clone(),
            title: session.title.clone(),
            created_at: session.created_at,
            updated_at: session.updated_at,
            entry_count: session.entries.len() as u32,
            open_items: crate::portable::assistant_session_open_items(session),
            related_media_ids: session.related_media_ids.clone(),
            related_source_ids: session.related_source_ids.clone(),
            related_clip_ids: session.related_clip_ids.clone(),
        }
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AssistantSessionsView {
    pub total: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub summaries: Vec<AssistantSessionSummaryView>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<crate::ProjectAssistantSession>,
}

/// One shader a project holds, with its source.
///
/// The source travels in the answer rather than being fetched per name, because the
/// renderer resolves a layer's shader while it builds a frame: a second round trip per
/// layer per frame would be a query in the middle of a render for a document that is
/// bounded at `MAX_HELD_SHADERS` entries of at most `MAX_SHADER_SOURCE_BYTES` each.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShaderSummary {
    pub id: crate::ShaderId,
    pub name: String,
    pub source: String,
}

/// One track of a held sequence, with its clips.
///
/// A sequence's timeline is read as ONE answer rather than through the paged root
/// queries, because a nested timeline is resolved while a frame is being built: a
/// page of forty clips would need the pagination loop a picker has, in the middle of
/// a render, for a timeline the ceiling already bounds at
/// `MAX_TIMELINE_CLIPS_PER_TRACK`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SequenceTrackView {
    pub track_id: TrackId,
    pub kind: TrackKind,
    pub state: TrackState,
    pub clips: Vec<TimelineClipState>,
}

/// One held sequence's whole timeline, for a renderer resolving a compound clip.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SequenceTimelineView {
    pub sequence_id: crate::SequenceId,
    pub name: String,
    pub sequence_frame_rate: Option<RationalRate>,
    pub sequence_canvas: Option<SequenceCanvas>,
    /// How long each of the sequence's frames integrates for.
    ///
    /// Carried because a nested programme's shutter IS read — `render_with_background`
    /// integrates the window the programme states — so a sequence authored with a 180° shutter
    /// was drawn with none. The root answers its shutter through `timeline.sequence.settings`;
    /// a sequence arrives in ONE answer and has no second query, so the value travels here.
    #[serde(default)]
    pub shutter: crate::ShutterInterval,
    pub tracks: Vec<SequenceTrackView>,
    /// The markers the sequence carries.
    ///
    /// Carried because a sequence may HAVE them — `timeline.marker.add` is one of the verbs a
    /// sequence may run — and the window hid its marker control on the strength of a comment
    /// about a type that does not exist in this tree. A view that cannot answer the question
    /// is the reason a control goes missing, so the answer travels with the rest of the
    /// sequence.
    #[serde(default)]
    pub markers: Vec<TimelineMarkerState>,
}

/// One held sequence as a list shows it.
///
/// A summary rather than the sequence: a client that wants to draw a picker needs a
/// name and a size, and a query answer carrying every inner timeline would make
/// listing the sequences cost as much as opening the project.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SequenceSummary {
    pub id: crate::SequenceId,
    pub name: String,
    pub tracks: usize,
    pub clips: usize,
    pub sequence_frame_rate: Option<RationalRate>,
    pub sequence_canvas: Option<SequenceCanvas>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TimelineSequenceSettings {
    pub sequence_frame_rate: Option<RationalRate>,
    pub sequence_canvas: Option<SequenceCanvas>,
    /// How long each output frame integrates for. Carried here so the preview and
    /// the export build their shutter from the settings read they already make,
    /// rather than from a second read that could disagree with it.
    #[serde(default)]
    pub shutter: crate::ShutterInterval,
    /// The programme's output stage. Carried by the settings query so a renderer
    /// builds its program from one read rather than two that could disagree.
    #[serde(default)]
    pub master: crate::MasterBus,
    /// The named channels several tracks feed, in creation order.
    ///
    /// Carried alongside the master for the same reason: a renderer that read the
    /// buses in a separate query could mix a project whose bus set changed between
    /// the two reads.
    #[serde(default)]
    pub buses: Vec<crate::AudioBus>,
}

/// One bounded, insertion-ordered page from the persistent media library.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MediaListPage {
    pub items: Vec<MediaItem>,
    pub total_count: usize,
    pub offset: usize,
    pub limit: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_offset: Option<usize>,
}

/// One track in the bounded `timeline.tracks` query result.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TimelineTrackSummary {
    pub track_id: TrackId,
    pub kind: TrackKind,
    pub clip_count: usize,
}

/// One bounded page from a track's clips in canonical timeline order.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TimelineClipPage {
    pub track_id: TrackId,
    pub items: Vec<LegacyTimelineClipState>,
    pub total_count: usize,
    pub offset: usize,
    pub limit: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_offset: Option<usize>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TimelineTrackSummaryV2 {
    pub track_id: TrackId,
    pub kind: TrackKind,
    pub state: TrackState,
    pub clip_count: usize,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TimelineClipPageV2 {
    pub track_id: TrackId,
    pub items: Vec<TimelineClipState>,
    pub total_count: usize,
    pub offset: usize,
    pub limit: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_offset: Option<usize>,
}

/// Arguments of the `timeline.clip` query: one clip by id.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TimelineClipQueryArguments {
    pub clip_id: ClipId,
}

/// One diagnostic from `timeline.problems` or `project.validate`.
///
/// `level` separates a real defect from a note: a missing media reference or a
/// same-track overlap is an `error`; a clip outside the canvas is a `warning`;
/// a gap, a cross-track overlap or a layered/transition relationship is `info`
/// only — intentional overlap and layering are never reported as defects.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TimelineProblem {
    pub level: String,
    pub code: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub track_id: Option<TrackId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clip_id: Option<ClipId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<RationalTime>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub range: Option<TimeRange>,
    pub message: String,
}

/// The answer to `timeline.overview`: every track with its clips, the sequence
/// settings and the markers, in one read (no per-track paging).
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TimelineOverview {
    pub frame_rate: Option<RationalRate>,
    pub canvas_width: Option<u32>,
    pub canvas_height: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shutter: Option<crate::ShutterInterval>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration: Option<RationalTime>,
    pub tracks: Vec<TimelineTrackOverview>,
    pub markers: Vec<TimelineMarkerState>,
}

/// One track and all of its clips in `timeline.overview`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TimelineTrackOverview {
    pub track_id: TrackId,
    pub kind: TrackKind,
    pub state: TrackState,
    pub clips: Vec<TimelineClipState>,
}

/// The answer to `timeline.problems`: grouped by severity, never mixed.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TimelineProblems {
    pub errors: Vec<TimelineProblem>,
    pub warnings: Vec<TimelineProblem>,
    pub info: Vec<TimelineProblem>,
}

/// The answer to `project.validate`: read-only, no change to the project.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectValidateResult {
    pub ok: bool,
    pub errors: Vec<TimelineProblem>,
    pub warnings: Vec<TimelineProblem>,
    pub info: Vec<TimelineProblem>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration: Option<RationalTime>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub canvas_width: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub canvas_height: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frame_rate: Option<RationalRate>,
    pub missing_media: Vec<MediaId>,
}

/// The answer to `timeline.clip`: one clip's full state (start, duration,
/// transform, keyframes, transitions, effects) without a track page.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TimelineClipView {
    pub track_id: TrackId,
    pub clip: TimelineClipState,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TimelineMarkerPage {
    pub items: Vec<TimelineMarkerState>,
    pub total_count: usize,
    pub offset: usize,
    pub limit: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_offset: Option<usize>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimelineSnapOperation {
    Move,
    TrimStart,
    TrimEnd,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimelineSnapMovingAnchor {
    None,
    Start,
    End,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimelineSnapTargetKind {
    None,
    TimelineZero,
    ClipStart,
    ClipEnd,
    Marker,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TimelineSnapResult {
    pub raw_target_time: RationalTime,
    pub resolved_target_time: RationalTime,
    pub snapped: bool,
    pub moving_anchor: TimelineSnapMovingAnchor,
    pub target_kind: TimelineSnapTargetKind,
    pub target_time: RationalTime,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_track_id: Option<TrackId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_clip_id: Option<ClipId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_marker_id: Option<MarkerId>,
}

/// Stable machine-readable operation failure categories.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OperationErrorCode {
    UnknownCommand,
    UnsupportedCommandSchema,
    UnknownQuery,
    UnsupportedQuerySchema,
    UnsupportedTransactionSchema,
    EmptyTransaction,
    CommandNotAllowedInTransaction,
    ProjectIdMismatch,
    ProjectInstanceMismatch,
    RevisionConflict,
    InvalidArguments,
    RevisionOverflow,
    NothingToUndo,
    NothingToRedo,
    HistoryConflict,
    HistoryStorageFailure,
    MediaIdAlreadyExists,
    MediaSourceAlreadyExists,
    MediaNotFound,
    MediaInUse,
    /// Project-owned audio could not be copied into the project's `media/` folder.
    MediaStorageFailure,
    TimelineTrackIdAlreadyExists,
    TimelineTrackNotFound,
    /// A bus a track names is not in the project, or a bus set would leave a
    /// track feeding one that is gone.
    TimelineBusNotFound,
    TimelineBusInUse,
    /// A ripple trim was asked for while the clip belongs to a link group.
    ///
    /// Refused rather than approximated: closing the gap shifts every later clip
    /// on the clip's track, and each member of the group sits on a track whose
    /// neighbours are different, so the gesture would move clips the person never
    /// selected.
    TimelineLinkedRippleUnsupported,
    TimelineTrackNotEmpty,
    TimelineTrackLocked,
    TimelineClipIdAlreadyExists,
    TimelineClipNotFound,
    TimelineMediaIncompatible,
    /// A link would hold fewer than two clips.
    ///
    /// A link is a promise between clips — they move and trim together — so a group of one
    /// promises nothing, and `ProjectTimeline::validate` refuses it when the file is read. The
    /// command refuses it where the mistake is, rather than writing a project the next save
    /// cannot load.
    TimelineLinkNeedsAnotherClip,
    /// A clip's kind has no track kind it may sit on.
    ///
    /// Four pairs are legal — media on video or audio, text on text, caption on caption,
    /// compound on video — and before this existed the fifth answer was
    /// `InvalidArguments`, whose whole sentence is "operation arguments are invalid". A
    /// person who dropped a title on a video track was told their arguments were wrong
    /// and not which argument: found by running `timeline insert-text` against a video
    /// track.
    TimelineClipKindIncompatible,
    TimelineOverlap,
    /// An overwrite would have to split a clip that contains the new span, which
    /// needs the caller's fragment id exactly as `timeline.clip.split` does.
    TimelineOverwriteSplitRequiresClipId,
    TimelineLimitExceeded,
    TimelineMarkerIdAlreadyExists,
    TimelineMarkerNotFound,
    /// A marker before the start of the timeline has nowhere to sit.
    ///
    /// Its own code because the shared "operation arguments are invalid" named neither of the
    /// two marker inputs and did not say what would be accepted: found by running `timeline
    /// add-marker --at -1/1`.
    TimelineMarkerTimeInvalid,
    /// A clip cannot begin before the timeline does.
    ///
    /// Distinct from `InvalidArguments` because the two send a person to different places:
    /// "operation arguments are invalid" names no field, and a negative start is a number
    /// they typed. The marker and split verbs were given their own codes for the same
    /// reason; this is the clip-start half of that set.
    TimelineClipStartInvalid,
    /// A clip has to last some time: a zero-length clip draws nothing and overlaps nothing.
    TimelineClipDurationInvalid,
    /// A cut has to land strictly INSIDE the clip: at either edge one half would be empty.
    ///
    /// Its own code because the shared "operation arguments are invalid" did not say that the
    /// number was a position within the clip rather than an absolute time — found by running
    /// `timeline split-clip --at 9/1` on a two-second clip.
    TimelineSplitPointOutsideClip,
    /// A slide borrows from both neighbours, so a clip at either end of its track
    /// has nothing to slide against.
    ///
    /// Its own code because the shared "operation arguments are invalid" sent a
    /// person looking at their `--delta`, which was the one argument that was
    /// right: found by running `timeline slide-clip` on a clip with a neighbour
    /// on one side only.
    TimelineSlideNeedsBothNeighbours,
    /// A slide moves the clip and lets its neighbours follow, so both must touch it
    /// exactly; a gap or an overlap on either side has nothing to borrow.
    TimelineSlideNeighboursMustTouch,
    /// A slide of this much would leave a neighbour with no time left, so the
    /// amount is wrong rather than the clip.
    TimelineSlideWouldEmptyNeighbour,
    /// A marker needs words, within `MAX_TIMELINE_MARKER_LABEL_BYTES`.
    TimelineMarkerLabelInvalid,
    /// A clip asks for more of its source than the source has.
    ///
    /// Its own code because the shared "operation arguments are invalid" named no field at all,
    /// and the field it was really about is not one a person types: a 1 s clip of a 0.5 s
    /// recording is refused, correctly, with a sentence that described none of the four numbers
    /// involved. Found by building a 2000-clip project against a half-second fixture.
    TimelineSourceRangeOutsideMedia,
    /// Portable context, bundle or session validation failed.
    PortableDataInvalid,
    /// A named authoring source is not in the bundle.
    AuthoringSourceNotFound,
    /// A named project Assistant session is not stored.
    AssistantSessionNotFound,
    /// No voice clip on the selected track overlaps the music clip.
    TimelineNothingToDuck,
    /// A compound clip names a sequence the document does not hold.
    TimelineSequenceNotFound,
    /// A compound clip would nest deeper than `MAX_COMPOUND_DEPTH`, or would
    /// reach a sequence it is already inside.
    TimelineSequenceTooDeep,
    /// A sequence is still named by a compound clip, so it cannot be removed.
    TimelineSequenceInUse,
    /// The name a sequence was given is blank or longer than `MAX_SEQUENCE_NAME_BYTES`.
    TimelineSequenceNameInvalid,
    /// The project already holds `MAX_HELD_SEQUENCES` sequences.
    TimelineSequenceLimitExceeded,
    /// A sequence with that id is already held, so creating it would overwrite one.
    TimelineSequenceIdAlreadyExists,
    /// No shader of that id is held by the project.
    ShaderNotFound,
    /// A layer still names the shader, so it cannot be removed.
    ShaderInUse,
    /// The command asked to run inside a sequence is not one that may.
    TimelineSequenceCommandNotAllowed,
}

/// A safe structured operation error with a stable code and optional context.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OperationError {
    pub code: OperationErrorCode,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current_revision: Option<ProjectRevision>,
}

impl OperationError {
    pub(crate) fn new(code: OperationErrorCode) -> Self {
        Self {
            code,
            current_revision: None,
        }
    }

    pub(super) fn revision_conflict(current_revision: ProjectRevision) -> Self {
        Self {
            code: OperationErrorCode::RevisionConflict,
            current_revision: Some(current_revision),
        }
    }
}

impl fmt::Display for OperationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = match self.code {
            OperationErrorCode::UnknownCommand => "unknown command",
            OperationErrorCode::UnsupportedCommandSchema => "unsupported command schema",
            OperationErrorCode::UnknownQuery => "unknown query",
            OperationErrorCode::UnsupportedQuerySchema => "unsupported query schema",
            OperationErrorCode::UnsupportedTransactionSchema => "unsupported transaction schema",
            OperationErrorCode::EmptyTransaction => "transaction contains no commands",
            OperationErrorCode::CommandNotAllowedInTransaction => {
                "command is not allowed in a transaction"
            }
            OperationErrorCode::ProjectIdMismatch => "command or query targets another project",
            OperationErrorCode::ProjectInstanceMismatch => {
                "command or query targets another project instance"
            }
            OperationErrorCode::RevisionConflict => "expected project revision is stale",
            OperationErrorCode::InvalidArguments => "operation arguments are invalid",
            OperationErrorCode::RevisionOverflow => "project revision cannot be incremented",
            OperationErrorCode::NothingToUndo => "there is no project change to undo",
            OperationErrorCode::NothingToRedo => "there is no project change to redo",
            OperationErrorCode::HistoryConflict => {
                "project state does not match the history change"
            }
            OperationErrorCode::HistoryStorageFailure => {
                "session history could not reserve storage"
            }
            OperationErrorCode::MediaIdAlreadyExists => "media ID already exists in the project",
            OperationErrorCode::MediaSourceAlreadyExists => {
                "media source already exists in the project"
            }
            OperationErrorCode::MediaNotFound => "media item was not found in the project",
            OperationErrorCode::MediaInUse => {
                "media item is referenced by one or more timeline clips"
            }
            OperationErrorCode::MediaStorageFailure => {
                "project-owned audio could not be stored in the project folder"
            }
            OperationErrorCode::TimelineTrackIdAlreadyExists => {
                "timeline track ID already exists in the project"
            }
            OperationErrorCode::TimelineTrackNotFound => "timeline track was not found",
            OperationErrorCode::TimelineBusNotFound => "audio bus was not found",
            OperationErrorCode::TimelineBusInUse => "audio bus is still fed by one or more tracks",
            OperationErrorCode::TimelineLinkedRippleUnsupported => {
                "a linked clip cannot be ripple trimmed"
            }
            OperationErrorCode::TimelineTrackNotEmpty => {
                "timeline track must be empty before it can be removed"
            }
            OperationErrorCode::TimelineTrackLocked => "timeline track is locked for editing",
            OperationErrorCode::TimelineClipIdAlreadyExists => {
                "timeline clip ID already exists in the project"
            }
            OperationErrorCode::TimelineClipNotFound => "timeline clip was not found",
            OperationErrorCode::TimelineNothingToDuck => "no voice clip overlaps the music clip",
            OperationErrorCode::TimelineSequenceNotFound => {
                "the sequence this command names is not held by the project"
            }
            OperationErrorCode::TimelineSequenceTooDeep => {
                "the sequence this clip names nests deeper than a sequence may"
            }
            OperationErrorCode::TimelineSequenceInUse => {
                "a compound clip still draws this sequence"
            }
            OperationErrorCode::TimelineSequenceNameInvalid => {
                "a sequence needs a name of 1 to 200 bytes"
            }
            OperationErrorCode::TimelineSequenceLimitExceeded => {
                "this project already holds as many sequences as it can"
            }
            OperationErrorCode::TimelineSequenceIdAlreadyExists => {
                "a sequence with that id is already held by this project"
            }
            OperationErrorCode::ShaderNotFound => "the shader this edit names is not held",
            OperationErrorCode::ShaderInUse => "a layer still draws this shader",
            OperationErrorCode::TimelineSequenceCommandNotAllowed => {
                "that command cannot be run inside a sequence"
            }
            OperationErrorCode::TimelineMediaIncompatible => {
                "media has no stream compatible with the timeline track"
            }
            OperationErrorCode::TimelineClipKindIncompatible => {
                "that kind of clip cannot sit on that kind of track"
            }
            OperationErrorCode::TimelineLinkNeedsAnotherClip => {
                "a link holds at least two clips, so one clip has nothing to be linked to"
            }
            OperationErrorCode::TimelineOverlap => {
                "timeline clip overlaps another clip on the same track"
            }
            OperationErrorCode::TimelineOverwriteSplitRequiresClipId => {
                "an overwrite inside an existing clip needs overwrite_split_clip_id"
            }
            OperationErrorCode::TimelineLimitExceeded => {
                "timeline operation exceeds a configured limit"
            }
            OperationErrorCode::TimelineMarkerIdAlreadyExists => {
                "timeline marker ID already exists in the project"
            }
            OperationErrorCode::TimelineMarkerNotFound => "timeline marker was not found",
            OperationErrorCode::TimelineMarkerTimeInvalid => {
                "a marker cannot sit before the start of the timeline"
            }
            OperationErrorCode::TimelineClipStartInvalid => {
                "a clip cannot start before the timeline does"
            }
            OperationErrorCode::TimelineClipDurationInvalid => {
                "a clip needs a duration greater than zero"
            }
            OperationErrorCode::TimelineMarkerLabelInvalid => {
                "a marker needs a label of 1 to 256 bytes"
            }
            OperationErrorCode::TimelineSplitPointOutsideClip => {
                "a split has to land inside the clip, after its start and before its end"
            }
            OperationErrorCode::TimelineSlideNeedsBothNeighbours => {
                "a slide needs a clip on both sides of the clip it moves"
            }
            OperationErrorCode::TimelineSlideNeighboursMustTouch => {
                "a slide needs both neighbours to touch that clip exactly"
            }
            OperationErrorCode::TimelineSlideWouldEmptyNeighbour => {
                "that slide would leave a neighbour with no duration"
            }
            OperationErrorCode::TimelineSourceRangeOutsideMedia => {
                "a clip cannot use more of its source than the source has"
            }
            OperationErrorCode::PortableDataInvalid => {
                "the project's portable authoring data is invalid"
            }
            OperationErrorCode::AuthoringSourceNotFound => {
                "no authoring source with that id or path is stored in the project"
            }
            OperationErrorCode::AssistantSessionNotFound => {
                "no project Assistant session with that id is stored"
            }
        };

        formatter.write_str(message)?;
        if let Some(revision) = self.current_revision {
            write!(formatter, " (current revision: {revision})")?;
        }
        Ok(())
    }
}

impl Error for OperationError {}

/// A transport-independent operation accepted by an active project session.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    content = "request",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum ApplicationRequest {
    Command(CommandEnvelope),
    Query(QueryEnvelope),
    Transaction(TransactionEnvelope),
    Export(ExportRequest),
    MotionMaterialize(MotionMaterializeRequest),
    Transcription(TranscriptionRequest),
}

/// A bounded request to turn a code file or an existing scene into a video.
///
/// Materialisation writes a persistent file and never changes the project; the
/// output is registered through the ordinary media and timeline commands. It
/// lives on the application contract because only the application runtime links
/// the FFmpeg encoder.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "operation",
    content = "request",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum MotionMaterializeRequest {
    FromCode {
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        source_path: String,
        destination: String,
        frame_rate_numerator: u32,
        frame_rate_denominator: u32,
        width: u32,
        height: u32,
        #[serde(default)]
        title: String,
    },
    FromScene {
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        scene_path: String,
        destination: String,
        frame_rate_numerator: u32,
        frame_rate_denominator: u32,
        width: u32,
        height: u32,
    },
}

/// Runtime-only export command routed through the same application and IPC path as edits.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "operation",
    content = "request",
    rename_all = "snake_case",
    deny_unknown_fields
)]
#[allow(clippy::large_enum_variant)]
pub enum ExportRequest {
    Start {
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        expected_project_revision: ProjectRevision,
        destination: String,
        #[serde(default)]
        profile: ExportProfile,
        /// How far a lossy profile may trade encoding time for quality.
        #[serde(default)]
        quality: ExportQuality,
        /// Tallest delivery resolution; `None` keeps the project canvas or the
        /// natural source size. Values are rounded down to an even dimension.
        #[serde(default)]
        short_side: Option<u32>,
        /// Which encoder path the job should take, chosen from the machine's
        /// measured capability. Resolved once when the job starts.
        #[serde(default)]
        performance: ExportPerformance,
        /// Whether frames are composited over transparency rather than black.
        ///
        /// `None` means "this profile's own answer": a folder of matte frames is
        /// transparent because that is what it is for, and a delivery is opaque
        /// because a codec that stores no alpha must never be handed a hole.
        /// `Some(true)` on a profile whose encoder keeps no alpha is refused
        /// rather than quietly delivering black, because a caller that asked for
        /// transparency and received black frames reports success for a file
        /// nobody wanted.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        transparent_background: Option<bool>,
        /// A previous delivery of the SAME project, whose unchanged frames may be
        /// copied instead of re-rendered.
        ///
        /// Named as a path rather than as "the last export", because the engine
        /// does not know which of several earlier deliveries a person wants, and
        /// guessing would reuse frames from a version they did not mean. The
        /// writer refuses a folder whose shape or frame count does not match, so a
        /// wrong answer here costs a re-render, never a wrong file.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reuse_from: Option<String>,
        /// Per-job encoding settings added for the extended export surface.
        /// Every field defaults, so an older client or receipt keeps its old
        /// meaning: project frame rate, project canvas, 8-bit video, profile
        /// default audio.
        #[serde(default)]
        settings: ExportSettings,
    },
    Status {
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        job_id: crate::JobId,
    },
    Cancel {
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        job_id: crate::JobId,
    },
    /// One render of a linked composition, started from its row.
    ///
    /// Its own variant rather than an `ExportRequest::Start` with a flag, because the two start
    /// from different questions: an export names a destination and a profile, a composition render
    /// names a LINK and takes its destination, size and rate from the row. Folding them would make
    /// every export argument optional.
    RenderComposition {
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        /// The `CompositionLink` whose render this is.
        link_id: String,
    },
    /// The state of a composition render.
    CompositionStatus {
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        job_id: crate::JobId,
    },
    /// Stops a composition render between frames.
    CancelComposition {
        project_id: ProjectId,
        project_instance_id: ProjectInstanceId,
        job_id: crate::JobId,
    },
}

/// How an export job should use the machine, as the settings and the export
/// dialog settle it. The profile steers encoder choice; an explicit encoder
/// name overrides it when that encoder opened on this machine.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportPerformance {
    #[serde(default)]
    pub profile: crate::PerformanceProfile,
    #[serde(default)]
    pub preferred_h264_encoder: Option<String>,
}

/// Per-job export choices beyond the profile and quality ladder.
///
/// Kept as one defaulted value on `ExportRequest::Start` so an old caller that
/// names none of these fields still requests exactly the export it requested
/// before: the project frame rate, the project canvas, 8-bit video and each
/// profile's historical audio track.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ExportSettings {
    /// Explicit Export FPS. `None`/incomplete means "Match project".
    pub export_frame_rate_numerator: Option<u32>,
    pub export_frame_rate_denominator: Option<u32>,
    /// Explicit output pixels for a Custom resolution. Both must be present.
    pub custom_width: Option<u32>,
    pub custom_height: Option<u32>,
    /// 8 or 10. Ten-bit is requested only where the chosen encoder supports it.
    pub video_bit_depth: u8,
    /// A target video bitrate in bits per second, overriding the quality ladder.
    pub video_bitrate_bps: Option<u64>,
    /// A CRF/CQ/quantizer value, overriding the quality ladder.
    pub video_crf: Option<u32>,
    /// Optional encoder speed preset name.
    pub encode_preset: Option<String>,
    /// ProRes profile: proxy, lt, 422, hq or 4444.
    pub prores_profile: Option<String>,
    /// Audio codec/mode: aac, opus, flac, alac, pcm or none. `None` keeps the
    /// historical default for the chosen profile.
    pub audio_codec: Option<String>,
    pub audio_bitrate_bps: Option<u32>,
    pub audio_sample_rate: u32,
    /// 16, 24 or 32f (32-bit float) for PCM/lossless encoders.
    pub audio_bit_depth: String,
    pub audio_channels: u32,
}

impl Default for ExportSettings {
    fn default() -> Self {
        Self {
            export_frame_rate_numerator: None,
            export_frame_rate_denominator: None,
            custom_width: None,
            custom_height: None,
            video_bit_depth: 8,
            video_bitrate_bps: None,
            video_crf: None,
            encode_preset: None,
            prores_profile: None,
            audio_codec: None,
            audio_bitrate_bps: None,
            audio_sample_rate: 48_000,
            audio_bit_depth: "16".to_owned(),
            audio_channels: 2,
        }
    }
}

impl ExportSettings {
    /// The explicit export rate when both halves are present and valid.
    #[allow(dead_code)]
    pub(crate) fn export_frame_rate(&self) -> Option<crate::RationalRate> {
        let numerator = self.export_frame_rate_numerator?;
        let denominator = self.export_frame_rate_denominator?;
        crate::RationalRate::new(numerator, denominator).ok()
    }

    pub fn audio_channels_checked(&self) -> u32 {
        match self.audio_channels {
            1 => 1,
            _ => 2,
        }
    }
}

/// Container and codec combination used for a rendered video export.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExportProfile {
    /// Large, lossless Matroska video with PCM audio.
    #[default]
    MatroskaFfv1PcmS16le,
    /// Smaller WebM delivery output using VP9 video and Opus audio.
    WebmVp9Opus,
    /// Broadly compatible MP4 output using H.264 video and AAC audio.
    Mp4H264Aac,
    /// Apple ProRes in a QuickTime (`.mov`) container, with PCM audio.
    ///
    /// The profile an editing house asks for when the file goes to another
    /// editor or a grade: intra-only frames, fast to seek, and a codec every
    /// NLE opens. The encoder is Apple's reference `prores` in FFmpeg (LGPL
    /// build), ten-bit 4:2:2, so the picture is not converted to a YUV 4:2:0
    /// delivery format on the way out. Audio is uncompressed PCM because that
    /// is what a `.mov` handoff carries; a lossy track would be a second
    /// generation before the other editor even starts.
    ProresMovPcmS16le,
    /// Audio only: one WAV of uncompressed 48 kHz stereo 16-bit PCM.
    ///
    /// A stem, not a video with its picture dropped. Nothing renders a frame,
    /// so an audio-only export costs the mix and one PCM pass — exporting a
    /// ten-minute timeline's audio does not composite 18 000 pictures.
    WavPcmS16le,
    /// A folder of numbered lossless RGBA PNG frames, one per rendered frame.
    ///
    /// The destination is a **directory**, not a file, and the frames are what a
    /// compositor, a grade or a matte pass takes as input: lossless, and with
    /// alpha intact.
    PngSequence,
    /// MP4 with HEVC/H.265 video and (normally) AAC audio. Preferred for 5K/6K/8K.
    Mp4H265Aac,
    /// WebM with AV1 video and Opus audio.
    WebmAv1Opus,
    /// MP4 with AV1 video and AAC audio.
    Mp4Av1Aac,
}

impl ExportProfile {
    /// How this profile is spelled on the wire.
    ///
    /// Derived from serde rather than written out: the enum is
    /// `#[serde(rename_all = "snake_case")]`, so a hand-written table beside it would be a
    /// second spelling of five words that already have one — and a record naming a
    /// profile this build does not spell is a record no later export can compare against.
    /// A profile from the name a person or a surface writes, or `None`.
    ///
    /// Every spelling here is one a caller already sends: the app's dialog, the CLI and the
    /// page all name a profile in words, and the aliases live in one table so a name added
    /// for one caller is a name the others accept. `None` for a name nobody publishes —
    /// the caller can then say which names exist instead of guessing a default.
    pub fn parse(name: &str) -> Option<Self> {
        match name.trim() {
            "mp4" | "mp4_h264_aac" => Some(Self::Mp4H264Aac),
            "webm" | "webm_vp9_opus" => Some(Self::WebmVp9Opus),
            "ffv1" | "mkv" | "matroska" | "matroska_ffv1_pcm_s16le" => {
                Some(Self::MatroskaFfv1PcmS16le)
            }
            "prores" | "mov" | "prores_mov_pcm_s16le" => Some(Self::ProresMovPcmS16le),
            "wav" | "wav_pcm_s16le" | "audio" => Some(Self::WavPcmS16le),
            "png" | "png_sequence" | "sequence" => Some(Self::PngSequence),
            "mp4_h265_aac" | "mp4_hevc" | "mp4_hevc_aac" | "hevc" | "h265" | "mp4_h265" => {
                Some(Self::Mp4H265Aac)
            }
            "webm_av1_opus" | "av1_webm" | "webm_av1" => Some(Self::WebmAv1Opus),
            "mp4_av1_aac" | "av1_mp4" | "mp4_av1" => Some(Self::Mp4Av1Aac),
            _ => None,
        }
    }

    pub fn wire_name(self) -> String {
        match serde_json::to_value(self) {
            Ok(serde_json::Value::String(name)) => name,
            _ => String::new(),
        }
    }

    /// Whether this profile writes a picture.
    ///
    /// Asked instead of matching on the variants at each call site: a caller
    /// that renders frames for a stem wastes minutes and produces an output
    /// whose size nobody asked for.
    pub const fn writes_video(self) -> bool {
        !matches!(self, Self::WavPcmS16le)
    }

    /// Whether this profile writes a folder of files rather than one file.
    ///
    /// A directory destination is a different publication contract — the atomic
    /// step is a folder rename, not a file rename — so a caller that assumes one
    /// path would publish a half-sequence.
    pub const fn writes_directory(self) -> bool {
        matches!(self, Self::PngSequence)
    }

    /// Whether this profile's encoder keeps the picture's alpha channel.
    ///
    /// The distinction decides whether a transparent background can reach the
    /// file at all. The lossless Matroska profile stores BGRA and keeps it; the
    /// PNG sequence stores RGBA and keeps it; H.264 and VP9 are YUV formats with
    /// no alpha plane, so a frame composited over transparency and handed to one
    /// of them arrives black where it should have arrived absent.
    pub const fn stores_alpha(self) -> bool {
        matches!(self, Self::MatroskaFfv1PcmS16le | Self::PngSequence)
    }

    /// Whether frames are composited over transparency when the caller does not
    /// say otherwise.
    ///
    /// A sequence is a matte pass — the one format whose purpose is to be laid
    /// over something — so it defaults to transparent. Everything else defaults
    /// to the opaque background it has always had: an export is a finished
    /// picture, and a hole in it is a defect rather than an option.
    pub const fn default_transparent_background(self) -> bool {
        self.writes_directory()
    }

    /// The file extension this profile produces.
    pub const fn extension(self) -> &'static str {
        match self {
            Self::MatroskaFfv1PcmS16le => "mkv",
            Self::WebmVp9Opus => "webm",
            Self::Mp4H264Aac => "mp4",
            Self::ProresMovPcmS16le => "mov",
            Self::WavPcmS16le => "wav",
            Self::PngSequence => "png",
            Self::Mp4H265Aac => "mp4",
            Self::WebmAv1Opus => "webm",
            Self::Mp4Av1Aac => "mp4",
        }
    }

    /// The container this profile writes, independent of the file extension.
    pub const fn container(self) -> &'static str {
        match self {
            Self::MatroskaFfv1PcmS16le => "matroska",
            Self::WebmVp9Opus | Self::WebmAv1Opus => "webm",
            Self::Mp4H264Aac | Self::Mp4H265Aac | Self::Mp4Av1Aac => "mp4",
            Self::ProresMovPcmS16le => "mov",
            Self::WavPcmS16le => "wav",
            Self::PngSequence => "directory",
        }
    }
}

/// What a lossy export may spend on quality.
///
/// A lossless profile ignores this: FFV1 has no rate control to trade. A lossy
/// profile spends more encoding time and more bytes for a cleaner picture in
/// `Quality`, and the fewest bytes per second in `Speed`. `Quality` is the
/// default because an export is usually the last thing a project does, and the
/// local host encodes far faster than it renders.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExportQuality {
    /// Spend the encoding time: slower encode, cleaner picture, larger file.
    #[default]
    Quality,
    /// Spend the least time: fastest encode, smaller file, visible artefacts.
    Speed,
    /// A middle setting between Faster and Quality.
    Balanced,
    /// A cleaner, larger delivery than Quality.
    High,
    /// Near-lossless master setting.
    Master,
}

impl ExportQuality {
    /// A quality from the name a caller writes. Anything unrecognised is the quality
    /// preference: a stale spelling should give a slower, better file rather than a faster,
    /// worse one the person did not ask for.
    pub fn parse(name: &str) -> Self {
        match name.trim() {
            "speed" | "faster" => Self::Speed,
            "balanced" => Self::Balanced,
            "high" => Self::High,
            "master" | "master_near_lossless" => Self::Master,
            _ => Self::Quality,
        }
    }

    /// The ladder from fastest/smallest to near-lossless.
    pub const ALL: [Self; 5] = [
        Self::Speed,
        Self::Balanced,
        Self::Quality,
        Self::High,
        Self::Master,
    ];

    /// How this quality is spelled on the wire, derived from serde for the same reason
    /// [`ExportProfile::wire_name`] is.
    pub fn wire_name(self) -> String {
        match serde_json::to_value(self) {
            Ok(serde_json::Value::String(name)) => name,
            _ => String::new(),
        }
    }
}
