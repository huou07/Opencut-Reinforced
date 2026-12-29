//! Portable project context: the embedded authoring bundle, its auto-generated
//! agent context, and the neutral project Assistant session archive.
//!
//! All three live inside `.orproj` so a single project file carries the source
//! material and working history needed to continue editing on another machine.
//! External media renders are never duplicated here; the manifest names them and
//! the verification report says which ones are not bundled.

use crate::composition_link::{COMPOSITION_LEDGER_FILE, CompositionSourceKind, load_ledger};
use crate::digest::sha256_hex;
use crate::media::{MediaSourceRef, is_valid_project_media_path, source_file_name};
use crate::{
    AiVideoGenerationSettings, ClipContent, ClipId, ClipSettings, MediaGenerationKind, MediaId,
    MediaItem, ProjectDocument, ProjectId, ProjectRevision, RationalRate, RationalTime,
    Scene3dDocument, SequenceCanvas, SequenceId, ShaderId, TrackId, TrackKind, TransitionReference,
};
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use flate2::{Compression, read::ZlibDecoder, write::ZlibEncoder};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::{Mutex, OnceLock};

pub const AUTHORING_BUNDLE_FORMAT: &str = "or-authoring-bundle";
pub const CURRENT_AUTHORING_BUNDLE_SCHEMA_VERSION: u32 = 1;
pub const PROJECT_AGENT_CONTEXT_FORMAT: &str = "or-project-agent-context";
pub const CURRENT_AGENT_CONTEXT_SCHEMA_VERSION: u32 = 1;
pub const PROJECT_SESSION_ARCHIVE_FORMAT: &str = "or-project-assistant-sessions";
pub const CURRENT_PROJECT_SESSION_ARCHIVE_SCHEMA_VERSION: u32 = 1;

pub const MAX_AGENT_CONTEXT_MARKDOWN_BYTES: usize = 512 * 1024;
pub const MAX_AGENT_NOTES_BYTES: usize = 128 * 1024;
pub const MAX_BUNDLE_SOURCES: usize = 512;
pub const MAX_BUNDLE_SOURCE_BYTES: usize = 24 * 1024 * 1024;
pub const MAX_BUNDLE_TOTAL_SOURCE_BYTES: usize = 32 * 1024 * 1024;
pub const MAX_BUNDLE_MISSING: usize = 512;
pub const MAX_BUNDLE_EXTERNAL_MEDIA: usize = 2_048;
pub const MAX_BUNDLE_PATH_BYTES: usize = 512;
pub const MAX_ASSISTANT_SESSIONS: usize = 64;
pub const MAX_ASSISTANT_SESSION_ENTRIES: usize = 2_000;
pub const MAX_ASSISTANT_ENTRY_TEXT_BYTES: usize = 64 * 1024;
pub const MAX_ASSISTANT_TOTAL_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_CONTEXT_SCENES: usize = 512;
pub const MAX_CONTEXT_SCENE_CLIPS: usize = 2_048;
pub const MAX_CONTEXT_TEXT_EXCERPT_CHARS: usize = 240;
pub const MAX_CONTEXT_VISIBLE_TEXT_ITEMS: usize = 40;
pub const MAX_CONTEXT_OPEN_ITEMS: usize = 512;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PortableError {
    UnsupportedFormat,
    UnsupportedSchemaVersion,
    InvalidField,
    InvalidPath,
    TooManySources,
    SourceTooLarge,
    BundleTooLarge,
    MissingBlob(String),
    CorruptBlob(String),
    UnsupportedCompression,
    InvalidSession,
    SessionTooLarge,
    TooManySessions,
    ArchiveUnreadable,
    Io(String),
}

impl PortableError {
    pub const fn code(&self) -> &'static str {
        match self {
            Self::UnsupportedFormat => "PORTABLE_FORMAT_UNSUPPORTED",
            Self::UnsupportedSchemaVersion => "PORTABLE_SCHEMA_UNSUPPORTED",
            Self::InvalidField => "PORTABLE_FIELD_INVALID",
            Self::InvalidPath => "PORTABLE_PATH_INVALID",
            Self::TooManySources => "BUNDLE_TOO_MANY_SOURCES",
            Self::SourceTooLarge => "BUNDLE_SOURCE_TOO_LARGE",
            Self::BundleTooLarge => "BUNDLE_TOO_LARGE",
            Self::MissingBlob(_) => "BUNDLE_BLOB_MISSING",
            Self::CorruptBlob(_) => "BUNDLE_BLOB_CORRUPT",
            Self::UnsupportedCompression => "BUNDLE_COMPRESSION_UNSUPPORTED",
            Self::InvalidSession | Self::SessionTooLarge | Self::TooManySessions => {
                "PROJECT_SESSION_INVALID"
            }
            Self::ArchiveUnreadable => "PROJECT_SESSION_ARCHIVE_UNREADABLE",
            Self::Io(_) => "PORTABLE_IO_ERROR",
        }
    }
}

impl std::fmt::Display for PortableError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnsupportedFormat => write!(formatter, "unsupported portable project format"),
            Self::UnsupportedSchemaVersion => {
                write!(formatter, "unsupported portable project schema version")
            }
            Self::InvalidField => write!(formatter, "portable project field is invalid"),
            Self::InvalidPath => write!(formatter, "portable project path is invalid"),
            Self::TooManySources => write!(formatter, "the authoring bundle has too many sources"),
            Self::SourceTooLarge => write!(formatter, "an authoring source exceeds the size limit"),
            Self::BundleTooLarge => {
                write!(formatter, "the authoring bundle exceeds the byte limit")
            }
            Self::MissingBlob(digest) => write!(formatter, "bundle blob {digest} is missing"),
            Self::CorruptBlob(digest) => write!(formatter, "bundle blob {digest} is corrupt"),
            Self::UnsupportedCompression => {
                write!(formatter, "bundle blob uses an unsupported compression")
            }
            Self::InvalidSession => write!(formatter, "a project Assistant session is invalid"),
            Self::SessionTooLarge => write!(formatter, "a project Assistant session is too large"),
            Self::TooManySessions => {
                write!(formatter, "the project has too many Assistant sessions")
            }
            Self::ArchiveUnreadable => {
                write!(
                    formatter,
                    "the project Assistant session archive is unreadable"
                )
            }
            Self::Io(message) => write!(formatter, "portable project I/O: {message}"),
        }
    }
}

impl std::error::Error for PortableError {}

/// One compressed content-addressed blob inside the `.orproj` document.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BundleBlob {
    pub compression: String,
    pub data: String,
    pub bytes: u64,
}

/// What kind of authoring resource a bundle source is.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BundleSourceKind {
    MotionScene,
    Script,
    Scene3d,
    Model,
    /// A project-owned audio/media file copied into `media/` and packaged inside
    /// the authoring bundle.
    Media,
    Dependency,
    Shader,
    Animation,
}

impl BundleSourceKind {
    pub const fn wire_name(self) -> &'static str {
        match self {
            Self::MotionScene => "motion_scene",
            Self::Script => "script",
            Self::Scene3d => "scene3d",
            Self::Model => "model",
            Self::Media => "media",
            Self::Dependency => "dependency",
            Self::Shader => "shader",
            Self::Animation => "animation",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim() {
            "motion_scene" | "motion" | "scene" => Some(Self::MotionScene),
            "script" | "code" => Some(Self::Script),
            "scene3d" | "3d" => Some(Self::Scene3d),
            "model" => Some(Self::Model),
            "media" | "audio" | "sound" => Some(Self::Media),
            "dependency" => Some(Self::Dependency),
            "shader" => Some(Self::Shader),
            "animation" | "curves" => Some(Self::Animation),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BundleRelationRole {
    GeneratedSource,
    Scene3dDocument,
    Dependency,
}

impl BundleRelationRole {
    pub const fn wire_name(self) -> &'static str {
        match self {
            Self::GeneratedSource => "generated_source",
            Self::Scene3dDocument => "scene3d_document",
            Self::Dependency => "dependency",
        }
    }
}

/// One source file packaged inside the project.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BundleSourceEntry {
    pub id: String,
    pub kind: BundleSourceKind,
    pub path: String,
    pub digest: String,
    pub size_bytes: u64,
}

impl BundleSourceEntry {
    pub fn is_valid(&self) -> bool {
        !self.id.trim().is_empty()
            && self.id.len() <= 200
            && self.path.len() <= MAX_BUNDLE_PATH_BYTES
            && is_safe_bundle_path(&self.path)
            && is_sha256_hex(&self.digest)
            && self.size_bytes as usize <= MAX_BUNDLE_SOURCE_BYTES
    }
}

/// Stable source → generated media → clip relationship.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BundleRelationship {
    pub source_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_id: Option<MediaId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub clip_ids: Vec<ClipId>,
    pub role: BundleRelationRole,
}

impl BundleRelationship {
    fn is_valid(&self) -> bool {
        !self.source_id.trim().is_empty()
            && self.source_id.len() <= 200
            && self.clip_ids.len() <= 10_000
    }
}

/// A dependency the project references but could not package, with the reason.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BundleMissingDependency {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_id: Option<MediaId>,
    pub path: String,
    pub kind: String,
    pub reason: String,
}

impl BundleMissingDependency {
    fn is_valid(&self) -> bool {
        self.path.len() <= MAX_BUNDLE_PATH_BYTES
            && !self.kind.is_empty()
            && self.kind.len() <= 64
            && !self.reason.is_empty()
            && self.reason.len() <= 512
            && self
                .source_id
                .as_deref()
                .is_none_or(|value| value.len() <= 200 && !value.trim().is_empty())
    }
}

/// A media render the project names but deliberately does not duplicate.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BundleExternalMedia {
    pub media_id: MediaId,
    pub name: String,
    pub role: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_relative: Option<String>,
    pub bundled: bool,
}

impl BundleExternalMedia {
    fn is_valid(&self) -> bool {
        self.name.len() <= 512
            && matches!(self.role.as_str(), "generated_render" | "external_media")
            && !self.bundled
            && self
                .project_relative
                .as_deref()
                .is_none_or(|path| path.len() <= MAX_BUNDLE_PATH_BYTES && is_safe_bundle_path(path))
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BundleManifest {
    pub sources: Vec<BundleSourceEntry>,
    pub relationships: Vec<BundleRelationship>,
    pub missing_dependencies: Vec<BundleMissingDependency>,
    pub external_media: Vec<BundleExternalMedia>,
    pub content_hash: String,
}

impl BundleManifest {
    pub fn is_valid(&self) -> bool {
        self.sources.len() <= MAX_BUNDLE_SOURCES
            && self.relationships.len() <= MAX_BUNDLE_SOURCES.saturating_mul(4)
            && self.missing_dependencies.len() <= MAX_BUNDLE_MISSING
            && self.external_media.len() <= MAX_BUNDLE_EXTERNAL_MEDIA
            && is_sha256_hex(&self.content_hash)
            && self.sources.iter().all(BundleSourceEntry::is_valid)
            && self.relationships.iter().all(BundleRelationship::is_valid)
            && self
                .missing_dependencies
                .iter()
                .all(BundleMissingDependency::is_valid)
            && self
                .external_media
                .iter()
                .all(BundleExternalMedia::is_valid)
    }
}

/// The portable authoring bundle embedded in a version-21 project document.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AuthoringBundle {
    pub format: String,
    pub schema_version: u32,
    pub manifest: BundleManifest,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub blobs: BTreeMap<String, BundleBlob>,
}

impl AuthoringBundle {
    pub fn empty() -> Self {
        let manifest = BundleManifest {
            sources: Vec::new(),
            relationships: Vec::new(),
            missing_dependencies: Vec::new(),
            external_media: Vec::new(),
            content_hash: String::new(),
        };
        Self {
            format: AUTHORING_BUNDLE_FORMAT.to_owned(),
            schema_version: CURRENT_AUTHORING_BUNDLE_SCHEMA_VERSION,
            manifest,
            blobs: BTreeMap::new(),
        }
    }

    pub fn validate(&self) -> Result<(), PortableError> {
        if self.format != AUTHORING_BUNDLE_FORMAT {
            return Err(PortableError::UnsupportedFormat);
        }
        if self.schema_version != CURRENT_AUTHORING_BUNDLE_SCHEMA_VERSION {
            return Err(PortableError::UnsupportedSchemaVersion);
        }
        if !self.manifest.is_valid() {
            return Err(PortableError::InvalidField);
        }
        let ids: BTreeSet<&str> = self
            .manifest
            .sources
            .iter()
            .map(|s| s.id.as_str())
            .collect();
        if ids.len() != self.manifest.sources.len() {
            return Err(PortableError::InvalidField);
        }
        let paths: BTreeSet<&str> = self
            .manifest
            .sources
            .iter()
            .map(|s| s.path.as_str())
            .collect();
        if paths.len() != self.manifest.sources.len() {
            return Err(PortableError::InvalidField);
        }
        for relationship in &self.manifest.relationships {
            if !ids.contains(relationship.source_id.as_str()) {
                return Err(PortableError::InvalidField);
            }
        }
        Ok(())
    }

    pub fn blob_bytes(&self, digest: &str) -> Result<Vec<u8>, PortableError> {
        let blob = self
            .blobs
            .get(digest)
            .ok_or_else(|| PortableError::MissingBlob(digest.to_owned()))?;
        let bytes =
            decompress_blob(blob).map_err(|_| PortableError::CorruptBlob(digest.to_owned()))?;
        if sha256_hex(&bytes) != digest {
            return Err(PortableError::CorruptBlob(digest.to_owned()));
        }
        Ok(bytes)
    }

    pub fn source_bytes(&self, source: &BundleSourceEntry) -> Result<Vec<u8>, PortableError> {
        let bytes = self.blob_bytes(&source.digest)?;
        if bytes.len() as u64 != source.size_bytes {
            return Err(PortableError::CorruptBlob(source.digest.clone()));
        }
        Ok(bytes)
    }
}

/// One scene in the generated timeline outline.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentContextClip {
    pub clip_id: ClipId,
    pub track_id: TrackId,
    pub track_kind: TrackKind,
    pub kind: String,
    pub start: RationalTime,
    pub duration: RationalTime,
    pub scene_offset: RationalTime,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_id: Option<MediaId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sequence_id: Option<SequenceId>,
    pub has_animation: bool,
    pub has_curves: bool,
    pub has_effects: bool,
    pub has_shader: bool,
    pub has_transition: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentContextScene {
    pub index: u32,
    pub title: String,
    pub start: RationalTime,
    pub duration: RationalTime,
    pub clips: Vec<AgentContextClip>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentContextSource {
    pub source_id: String,
    pub kind: BundleSourceKind,
    pub path: String,
    pub digest: String,
    pub size_bytes: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub media_ids: Vec<MediaId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub clip_ids: Vec<ClipId>,
    pub role: BundleRelationRole,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentContextClipImportance {
    pub clip_id: ClipId,
    pub track_id: TrackId,
    pub reasons: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentContextShader {
    pub shader_id: ShaderId,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub digest: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentContextSessionSummary {
    pub session_id: String,
    pub title: String,
    pub entry_count: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<u64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub open_items: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recent_requests: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub related_media_ids: Vec<MediaId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub related_source_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub related_clip_ids: Vec<ClipId>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentContextRenderOnlyMedia {
    pub media_id: MediaId,
    pub name: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub clip_ids: Vec<ClipId>,
    pub reason: String,
}

/// Structured data beside the Markdown context; CLI reads exact fields from here.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentContextData {
    pub project_id: ProjectId,
    pub name: String,
    pub revision: ProjectRevision,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub canvas: Option<SequenceCanvas>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame_rate: Option<RationalRate>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<RationalTime>,
    pub ai_generation: AiVideoGenerationSettings,
    pub summary: String,
    pub markers: Vec<String>,
    pub visible_text: Vec<String>,
    pub scenes: Vec<AgentContextScene>,
    pub sources: Vec<AgentContextSource>,
    pub important_clips: Vec<AgentContextClipImportance>,
    pub shaders: Vec<AgentContextShader>,
    pub session_summaries: Vec<AgentContextSessionSummary>,
    pub render_only_media: Vec<AgentContextRenderOnlyMedia>,
    pub missing_dependencies: Vec<BundleMissingDependency>,
    pub external_media: Vec<BundleExternalMedia>,
    pub open_items: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bundle_content_hash: Option<String>,
}

impl AgentContextData {
    pub fn is_valid(&self) -> bool {
        self.name.len() <= 4096
            && self.summary.len() <= 4096
            && self.scenes.len() <= MAX_CONTEXT_SCENES
            && self.scenes.iter().all(|scene| {
                scene.clips.len() <= MAX_CONTEXT_SCENE_CLIPS
                    && scene.title.len() <= 512
                    && scene.clips.iter().all(|clip| {
                        clip.kind.len() <= 32
                            && clip
                                .media_name
                                .as_deref()
                                .is_none_or(|name| name.len() <= 1024)
                            && clip.source_id.as_deref().is_none_or(|id| id.len() <= 200)
                            && clip.text.as_deref().is_none_or(|text| text.len() <= 1024)
                    })
            })
            && self.sources.len() <= MAX_BUNDLE_SOURCES * 4
            && self.important_clips.len() <= MAX_CONTEXT_SCENES * 8
            && self.shaders.len() <= 128
            && self.session_summaries.len() <= MAX_ASSISTANT_SESSIONS
            && self.render_only_media.len() <= MAX_BUNDLE_EXTERNAL_MEDIA
            && self.missing_dependencies.len() <= MAX_BUNDLE_MISSING
            && self.external_media.len() <= MAX_BUNDLE_EXTERNAL_MEDIA
            && self.open_items.len() <= MAX_CONTEXT_OPEN_ITEMS
            && self.open_items.iter().all(|item| item.len() <= 1024)
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectAgentContext {
    pub format: String,
    pub schema_version: u32,
    pub generated_revision: ProjectRevision,
    pub source_hash: String,
    pub manual_notes: String,
    pub data: AgentContextData,
    pub markdown: String,
}

impl ProjectAgentContext {
    pub fn is_valid(&self) -> bool {
        self.format == PROJECT_AGENT_CONTEXT_FORMAT
            && self.schema_version == CURRENT_AGENT_CONTEXT_SCHEMA_VERSION
            && is_sha256_hex(&self.source_hash)
            && self.manual_notes.len() <= MAX_AGENT_NOTES_BYTES
            && self.markdown.len() <= MAX_AGENT_CONTEXT_MARKDOWN_BYTES
            && self.data.is_valid()
    }

    pub fn validate(&self) -> Result<(), PortableError> {
        if self.format != PROJECT_AGENT_CONTEXT_FORMAT {
            return Err(PortableError::UnsupportedFormat);
        }
        if self.schema_version != CURRENT_AGENT_CONTEXT_SCHEMA_VERSION {
            return Err(PortableError::UnsupportedSchemaVersion);
        }
        if !self.is_valid() {
            return Err(PortableError::InvalidField);
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProjectAssistantRole {
    User,
    Assistant,
    Tool,
    Decision,
    Change,
    Note,
    Error,
    WorkItem,
}

impl ProjectAssistantRole {
    pub const fn wire_name(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Assistant => "assistant",
            Self::Tool => "tool",
            Self::Decision => "decision",
            Self::Change => "change",
            Self::Note => "note",
            Self::Error => "error",
            Self::WorkItem => "work_item",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "user" | "user_request" | "request" => Some(Self::User),
            "assistant" | "assistant_message" => Some(Self::Assistant),
            "tool" | "tool_call" | "tool_result" => Some(Self::Tool),
            "decision" => Some(Self::Decision),
            "change" | "edit" => Some(Self::Change),
            "note" => Some(Self::Note),
            "error" | "problem" | "issue" => Some(Self::Error),
            "work_item" | "todo" | "open_work" => Some(Self::WorkItem),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectAssistantEntry {
    pub sequence: u64,
    pub role: ProjectAssistantRole,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub media_ids: Vec<MediaId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub source_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub clip_ids: Vec<ClipId>,
}

impl ProjectAssistantEntry {
    fn validate(&self) -> Result<(), PortableError> {
        if self.text.len() > MAX_ASSISTANT_ENTRY_TEXT_BYTES
            || self
                .detail
                .as_deref()
                .is_some_and(|detail| detail.len() > MAX_ASSISTANT_ENTRY_TEXT_BYTES)
            || self
                .tool_name
                .as_deref()
                .is_some_and(|name| name.len() > 256)
            || self
                .tool_kind
                .as_deref()
                .is_some_and(|kind| kind.len() > 128)
            || self.state.as_deref().is_some_and(|state| state.len() > 128)
            || self.source_ids.len() > 256
            || self.media_ids.len() > 256
            || self.clip_ids.len() > 256
        {
            return Err(PortableError::SessionTooLarge);
        }
        Ok(())
    }
}

/// A transport-neutral Assistant session stored in the project file.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectAssistantSession {
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<u64>,
    #[serde(default)]
    pub entries: Vec<ProjectAssistantEntry>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub open_items: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub related_media_ids: Vec<MediaId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub related_source_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub related_clip_ids: Vec<ClipId>,
}

impl ProjectAssistantSession {
    pub fn validate(&self) -> Result<(), PortableError> {
        if self.id.trim().is_empty()
            || self.id.len() > 200
            || self.title.len() > 512
            || self.entries.len() > MAX_ASSISTANT_SESSION_ENTRIES
            || self.open_items.len() > 256
            || self.open_items.iter().any(|item| item.len() > 4096)
            || self.related_media_ids.len() > 512
            || self.related_source_ids.len() > 512
            || self.related_clip_ids.len() > 512
        {
            return Err(PortableError::InvalidSession);
        }
        let mut previous = None;
        for entry in &self.entries {
            entry.validate()?;
            if let Some(before) = previous
                && entry.sequence <= before
            {
                return Err(PortableError::InvalidSession);
            }
            previous = Some(entry.sequence);
        }
        if self.serialized_size() > MAX_ASSISTANT_TOTAL_BYTES {
            return Err(PortableError::SessionTooLarge);
        }
        Ok(())
    }

    pub fn serialized_size(&self) -> usize {
        serde_json::to_vec(self)
            .map(|bytes| bytes.len())
            .unwrap_or(usize::MAX)
    }
}

/// Compressed, integrity-checked archive of every project Assistant session.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectSessionArchive {
    pub format: String,
    pub schema_version: u32,
    pub compression: String,
    pub digest: String,
    pub bytes: u64,
    pub data: String,
}

impl ProjectSessionArchive {
    pub fn encode(sessions: &[ProjectAssistantSession]) -> Result<Option<Self>, PortableError> {
        if sessions.is_empty() {
            return Ok(None);
        }
        if sessions.len() > MAX_ASSISTANT_SESSIONS {
            return Err(PortableError::TooManySessions);
        }
        let mut ids = HashSet::new();
        for session in sessions {
            session.validate()?;
            if !ids.insert(session.id.clone()) {
                return Err(PortableError::InvalidSession);
            }
        }
        let bytes = serde_json::to_vec(sessions).map_err(|_| PortableError::InvalidSession)?;
        if bytes.len() > MAX_ASSISTANT_TOTAL_BYTES {
            return Err(PortableError::SessionTooLarge);
        }
        let blob = compress_bytes(&bytes)?;
        Ok(Some(Self {
            format: PROJECT_SESSION_ARCHIVE_FORMAT.to_owned(),
            schema_version: CURRENT_PROJECT_SESSION_ARCHIVE_SCHEMA_VERSION,
            compression: blob.compression,
            digest: sha256_hex(&bytes),
            bytes: bytes.len() as u64,
            data: blob.data,
        }))
    }

    pub fn decode(&self) -> Result<Vec<ProjectAssistantSession>, PortableError> {
        if self.format != PROJECT_SESSION_ARCHIVE_FORMAT {
            return Err(PortableError::UnsupportedFormat);
        }
        if self.schema_version != CURRENT_PROJECT_SESSION_ARCHIVE_SCHEMA_VERSION {
            return Err(PortableError::UnsupportedSchemaVersion);
        }
        if self.bytes as usize > MAX_ASSISTANT_TOTAL_BYTES {
            return Err(PortableError::SessionTooLarge);
        }
        let blob = BundleBlob {
            compression: self.compression.clone(),
            data: self.data.clone(),
            bytes: self.bytes,
        };
        let bytes = decompress_blob(&blob)?;
        if sha256_hex(&bytes) != self.digest {
            return Err(PortableError::ArchiveUnreadable);
        }
        let sessions: Vec<ProjectAssistantSession> =
            serde_json::from_slice(&bytes).map_err(|_| PortableError::ArchiveUnreadable)?;
        if sessions.len() > MAX_ASSISTANT_SESSIONS {
            return Err(PortableError::TooManySessions);
        }
        let mut ids = HashSet::new();
        for session in &sessions {
            session.validate()?;
            if !ids.insert(session.id.clone()) {
                return Err(PortableError::InvalidSession);
            }
        }
        Ok(sessions)
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BundleIssue {
    pub code: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_id: Option<MediaId>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BundleVerification {
    pub integrity_ok: bool,
    pub portable_complete: bool,
    pub context_in_sync: bool,
    pub source_count: u32,
    pub blob_count: u32,
    pub total_source_bytes: u64,
    pub missing_dependency_count: u32,
    pub external_media_count: u32,
    pub issues: Vec<BundleIssue>,
    pub missing_dependencies: Vec<BundleMissingDependency>,
    pub external_media: Vec<BundleExternalMedia>,
    pub render_only_media: Vec<AgentContextRenderOnlyMedia>,
    pub current_context_hash: Option<String>,
    pub recorded_context_hash: Option<String>,
}

/// Source/relationship rows exposed by the bundle query without blob payloads.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AuthoringBundleSummary {
    pub format: String,
    pub schema_version: u32,
    pub manifest: BundleManifest,
    pub blob_count: u32,
    pub blob_bytes: u64,
}

impl AuthoringBundleSummary {
    pub fn from_bundle(bundle: &AuthoringBundle) -> Self {
        Self {
            format: bundle.format.clone(),
            schema_version: bundle.schema_version,
            manifest: bundle.manifest.clone(),
            blob_count: bundle.blobs.len() as u32,
            blob_bytes: bundle
                .blobs
                .values()
                .map(|blob| blob.data.len() as u64)
                .sum(),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AuthoringSourceContent {
    pub source: BundleSourceEntry,
    pub content_base64: String,
    pub utf8_text: Option<String>,
    pub media_ids: Vec<MediaId>,
    pub clip_ids: Vec<ClipId>,
}

/// What one sync pass changed, for CLI reports and tests.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PortableSyncReport {
    pub source_count: u32,
    pub blob_count: u32,
    pub total_source_bytes: u64,
    pub missing_dependency_count: u32,
    pub external_media_count: u32,
    pub render_only_count: u32,
    pub sources_added: u32,
    pub sources_updated: u32,
    pub sources_removed: u32,
    pub context_changed: bool,
    pub bundle_changed: bool,
}

impl From<&PortableError> for String {
    fn from(error: &PortableError) -> Self {
        error.to_string()
    }
}

// ---------------------------------------------------------------------------
// Compression and path helpers
// ---------------------------------------------------------------------------

/// Compression name for a zlib-compressed blob whose payload is base64 text in
/// memory (and in the legacy `<= 21` JSON files).
pub(crate) const BLOB_COMPRESSION_ZLIB_BASE64: &str = "zlib+base64";
/// Payload stored as-is: an uncompressible source (MP3, JPG, GLB, MP4) is kept
/// raw instead of being inflated through zlib and base64 (schema 22; legacy
/// files only carry `zlib+base64`).
pub(crate) const BLOB_COMPRESSION_RAW: &str = "raw";

pub(crate) fn compress_bytes(bytes: &[u8]) -> Result<BundleBlob, PortableError> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder
        .write_all(bytes)
        .map_err(|error| PortableError::Io(error.to_string()))?;
    let compressed = encoder
        .finish()
        .map_err(|error| PortableError::Io(error.to_string()))?;
    // Only keep the compressed form when it actually saves bytes. Compressing
    // an already-compressed source (MP3/JPG/GLB/MP4) never shrinks it and used
    // to make the embedded copy 1.29–1.33x its own size once base64 was applied
    // (2026-12-28 audit).
    if compressed.len() < bytes.len() {
        Ok(BundleBlob {
            compression: BLOB_COMPRESSION_ZLIB_BASE64.to_owned(),
            data: BASE64.encode(compressed),
            bytes: bytes.len() as u64,
        })
    } else {
        Ok(BundleBlob {
            compression: BLOB_COMPRESSION_RAW.to_owned(),
            data: BASE64.encode(bytes),
            bytes: bytes.len() as u64,
        })
    }
}

pub(crate) fn decompress_blob(blob: &BundleBlob) -> Result<Vec<u8>, PortableError> {
    if blob.bytes as usize > MAX_BUNDLE_SOURCE_BYTES.max(MAX_ASSISTANT_TOTAL_BYTES) {
        return Err(PortableError::BundleTooLarge);
    }
    let payload = BASE64
        .decode(blob.data.as_bytes())
        .map_err(|_| PortableError::ArchiveUnreadable)?;
    match blob.compression.as_str() {
        BLOB_COMPRESSION_ZLIB_BASE64 | "zlib" => {
            let mut decoder = ZlibDecoder::new(payload.as_slice());
            let mut bytes = Vec::new();
            decoder
                .by_ref()
                .take(blob.bytes.saturating_add(1))
                .read_to_end(&mut bytes)
                .map_err(|_| PortableError::ArchiveUnreadable)?;
            if bytes.len() as u64 != blob.bytes {
                return Err(PortableError::ArchiveUnreadable);
            }
            Ok(bytes)
        }
        BLOB_COMPRESSION_RAW => {
            if payload.len() as u64 != blob.bytes {
                return Err(PortableError::ArchiveUnreadable);
            }
            Ok(payload)
        }
        _ => Err(PortableError::UnsupportedCompression),
    }
}

/// The bytes a blob keeps on disk in the schema-22 blob store: the zlib stream
/// for a compressed blob, the raw bytes otherwise (no base64 layer).
pub(crate) fn blob_store_payload(blob: &BundleBlob) -> Result<(String, Vec<u8>), PortableError> {
    let payload = BASE64
        .decode(blob.data.as_bytes())
        .map_err(|_| PortableError::ArchiveUnreadable)?;
    let stored = match blob.compression.as_str() {
        BLOB_COMPRESSION_ZLIB_BASE64 | "zlib" => "zlib",
        BLOB_COMPRESSION_RAW => "raw",
        _ => return Err(PortableError::UnsupportedCompression),
    };
    Ok((stored.to_owned(), payload))
}

/// Rebuilds the in-memory blob form from a schema-22 blob store payload.
pub(crate) fn blob_from_store_payload(
    compression: &str,
    payload: Vec<u8>,
    bytes: u64,
) -> Result<BundleBlob, PortableError> {
    let memory_compression = match compression {
        "zlib" => BLOB_COMPRESSION_ZLIB_BASE64,
        BLOB_COMPRESSION_RAW => BLOB_COMPRESSION_RAW,
        _ => return Err(PortableError::UnsupportedCompression),
    };
    Ok(BundleBlob {
        compression: memory_compression.to_owned(),
        data: BASE64.encode(payload),
        bytes,
    })
}

pub fn is_sha256_hex(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
}

pub fn is_safe_bundle_path(path: &str) -> bool {
    if path.is_empty()
        || path.len() > MAX_BUNDLE_PATH_BYTES
        || path.starts_with('/')
        || path.starts_with('\\')
        || path.contains("://")
        || path.contains('\\')
        || path.chars().any(char::is_control)
    {
        return false;
    }
    path.split('/')
        .all(|part| !part.is_empty() && part != "." && part != "..")
}

/// Normalises a path into slash-separated relative components, refusing escapes.
pub fn portable_relative_path(path: &Path) -> Option<String> {
    let mut parts = Vec::new();
    for component in path.components() {
        match component {
            Component::Normal(part) => {
                let text = part.to_str()?;
                if text.is_empty() || text.chars().any(char::is_control) {
                    return None;
                }
                parts.push(text.to_owned());
            }
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    if parts.is_empty() {
        return None;
    }
    let joined = parts.join("/");
    is_safe_bundle_path(&joined).then_some(joined)
}

fn sanitize_component(text: &str) -> String {
    let cleaned: String = text
        .chars()
        .map(|character| {
            if character.is_control()
                || matches!(
                    character,
                    '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'
                )
            {
                '_'
            } else {
                character
            }
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.').trim();
    if trimmed.is_empty() {
        "source".to_owned()
    } else {
        trimmed.chars().take(96).collect()
    }
}

fn sanitize_relative_ref(reference: &str) -> Option<String> {
    let path = Path::new(reference);
    portable_relative_path(path).or_else(|| {
        let trimmed = reference.trim().replace('\\', "/");
        if trimmed.is_empty() || trimmed.starts_with('/') || trimmed.contains("://") {
            return None;
        }
        let parts: Vec<&str> = trimmed
            .split('/')
            .filter(|part| !part.is_empty() && *part != ".")
            .collect();
        if parts.is_empty() || parts.contains(&"..") {
            return None;
        }
        let joined = parts.join("/");
        (joined.len() <= MAX_BUNDLE_PATH_BYTES && is_safe_bundle_path(&joined)).then_some(joined)
    })
}

fn display_file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "source".to_owned())
}

// ---------------------------------------------------------------------------
// Secret/credential scrubbing and session normalisation
// ---------------------------------------------------------------------------

const SECRET_PREFIXES: [&str; 7] = [
    "sk-",
    "sk_",
    "ghp_",
    "github_pat_",
    "xoxb-",
    "xoxp-",
    "AKIA",
];
const SECRET_WORDS: [&str; 8] = [
    "password",
    "passwd",
    "secret",
    "token",
    "api_key",
    "apikey",
    "authorization",
    "credential",
];

/// Removes obvious credentials from a stored message. This is deliberately a
/// conservative token scrub, not a claim that arbitrary prose can be classified.
pub fn redact_sensitive_text(text: &str) -> String {
    let text = text.replace('\u{0000}', "");
    let mut output = String::with_capacity(text.len());
    let lines: Vec<&str> = text.split('\n').collect();
    let mut skip_private_key = false;
    for (index, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with("-----BEGIN") && trimmed.contains("PRIVATE KEY") {
            output.push_str("-----BEGIN PRIVATE KEY [redacted-----");
            skip_private_key = true;
        } else if skip_private_key {
            if trimmed.starts_with("-----END") && trimmed.contains("PRIVATE KEY") {
                output.push_str("-----END PRIVATE KEY-----");
                skip_private_key = false;
            } else {
                output.push_str("[redacted private key material]");
            }
        } else {
            output.push_str(&redact_line(line));
        }
        if index + 1 < lines.len() {
            output.push('\n');
        }
    }
    output
}

fn redact_line(line: &str) -> String {
    let mut output = Vec::<String>::new();
    let mut redact_next = false;
    for raw in line.split_whitespace() {
        if redact_next {
            output.push("[redacted]".to_owned());
            redact_next = false;
            continue;
        }
        let lower = raw.to_ascii_lowercase();
        if lower == "bearer" {
            output.push(raw.to_owned());
            redact_next = true;
            continue;
        }
        if SECRET_PREFIXES.iter().any(|prefix| raw.starts_with(prefix)) {
            output.push("[redacted]".to_owned());
            continue;
        }
        if let Some((key, _)) = raw.split_once('=')
            && SECRET_WORDS
                .iter()
                .any(|word| key.to_ascii_lowercase().contains(word))
        {
            output.push(format!("{key}=[redacted]"));
            continue;
        }
        if let Some((key, _)) = raw.split_once(':')
            && SECRET_WORDS
                .iter()
                .any(|word| key.to_ascii_lowercase().contains(word))
            && !raw.starts_with("http")
        {
            output.push(format!("{key}:[redacted]"));
            continue;
        }
        output.push(raw.to_owned());
    }
    output.join(" ")
}

fn bounded_text(text: &str, max_bytes: usize) -> Result<String, PortableError> {
    if text.len() > max_bytes {
        return Err(PortableError::SessionTooLarge);
    }
    Ok(redact_sensitive_text(text))
}

fn optional_text(value: Option<String>, max_bytes: usize) -> Result<Option<String>, PortableError> {
    match value {
        None => Ok(None),
        Some(value) => {
            if value.trim().is_empty() {
                Ok(None)
            } else {
                bounded_text(&value, max_bytes).map(Some)
            }
        }
    }
}

fn excerpt(text: &str, max_chars: usize) -> String {
    let text = text.replace(['\r', '\n'], " ");
    let trimmed = text.trim();
    if trimmed.chars().count() <= max_chars {
        return trimmed.to_owned();
    }
    let mut short: String = trimmed.chars().take(max_chars).collect();
    short.push('…');
    short
}

/// Validates and sanitises a session before it enters the project file.
pub fn sanitize_assistant_session(
    session: &ProjectAssistantSession,
) -> Result<ProjectAssistantSession, PortableError> {
    let id = if session.id.trim().is_empty() {
        uuid::Uuid::new_v4().to_string()
    } else {
        session.id.trim().to_owned()
    };
    if id.len() > 200 || id.chars().any(char::is_control) {
        return Err(PortableError::InvalidSession);
    }
    let title = if session.title.trim().is_empty() {
        "Session".to_owned()
    } else {
        bounded_text(&session.title, 512)?
    };
    if session.entries.len() > MAX_ASSISTANT_SESSION_ENTRIES {
        return Err(PortableError::SessionTooLarge);
    }
    let mut entries = Vec::with_capacity(session.entries.len());
    for entry in &session.entries {
        entries.push(ProjectAssistantEntry {
            sequence: entry.sequence,
            role: entry.role,
            text: bounded_text(&entry.text, MAX_ASSISTANT_ENTRY_TEXT_BYTES)?,
            tool_name: optional_text(entry.tool_name.clone(), 256)?,
            tool_kind: optional_text(entry.tool_kind.clone(), 128)?,
            state: optional_text(entry.state.clone(), 128)?,
            detail: optional_text(entry.detail.clone(), MAX_ASSISTANT_ENTRY_TEXT_BYTES)?,
            at_ms: entry.at_ms,
            media_ids: entry.media_ids.clone(),
            source_ids: entry.source_ids.clone(),
            clip_ids: entry.clip_ids.clone(),
        });
    }
    let mut open_items = Vec::with_capacity(session.open_items.len());
    for item in &session.open_items {
        let clean = bounded_text(item, 4096)?;
        if !clean.trim().is_empty() {
            open_items.push(clean);
        }
    }
    let clean = ProjectAssistantSession {
        id,
        title,
        created_at: session.created_at,
        updated_at: session.updated_at,
        entries,
        open_items,
        related_media_ids: session.related_media_ids.clone(),
        related_source_ids: session.related_source_ids.clone(),
        related_clip_ids: session.related_clip_ids.clone(),
    };
    clean.validate()?;
    if clean.serialized_size() > MAX_ASSISTANT_TOTAL_BYTES {
        return Err(PortableError::SessionTooLarge);
    }
    Ok(clean)
}

/// The open work a session reports, combining explicit open items and
/// work-item entries so a neutral transcript stays useful on another machine.
pub fn assistant_session_open_items(session: &ProjectAssistantSession) -> Vec<String> {
    let mut items = session.open_items.clone();
    for entry in &session.entries {
        if entry.role == ProjectAssistantRole::WorkItem && !entry.text.trim().is_empty() {
            let text = entry.text.trim().to_owned();
            if !items.contains(&text) {
                items.push(text);
            }
        }
    }
    items
}

// ---------------------------------------------------------------------------
// Accessors shared by context and bundle builders
// ---------------------------------------------------------------------------

fn clip_kind_name(content: &ClipContent) -> &'static str {
    match content {
        ClipContent::Media { .. } => "media",
        ClipContent::Text { .. } => "text",
        ClipContent::Caption { .. } => "caption",
        ClipContent::Compound { .. } => "compound",
    }
}

fn transition_summary(transition: &Option<TransitionReference>) -> Option<String> {
    transition
        .as_ref()
        .map(|transition| format!("{:?}", transition.kind).to_lowercase())
}

fn media_label(item: &MediaItem) -> String {
    let file_name = source_file_name(item.source())
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| match item.source() {
            MediaSourceRef::Scene3d { .. } => "inline 3D scene".to_owned(),
            _ => "media".to_owned(),
        });
    match item.source() {
        MediaSourceRef::Scene3d { scene } => Scene3dDocument::parse(scene)
            .map(|document| format!("3D scene: {}", document.name))
            .unwrap_or(file_name),
        _ => file_name,
    }
}

fn clips_by_media(document: &ProjectDocument) -> HashMap<MediaId, Vec<ClipId>> {
    let mut map: HashMap<MediaId, Vec<ClipId>> = HashMap::new();
    let mut collect_timeline = |timeline: &crate::ProjectTimeline| {
        for track in timeline.tracks() {
            for clip in track.clips() {
                if let Some(media_id) = clip.media_id() {
                    let ids = map.entry(media_id).or_default();
                    if !ids.contains(&clip.id()) {
                        ids.push(clip.id());
                    }
                }
            }
        }
    };
    collect_timeline(document.timeline());
    for sequence in document.sequences() {
        collect_timeline(sequence.timeline());
    }
    map
}

fn format_time(time: RationalTime) -> String {
    let seconds = time.numerator() as f64 / f64::from(time.denominator().max(1));
    let sign = if seconds < 0.0 { "-" } else { "" };
    let seconds = seconds.abs();
    let minutes = (seconds / 60.0).floor() as u64;
    let remainder = seconds - minutes as f64 * 60.0;
    format!(
        "{sign}{minutes:02}:{remainder:06.3} ( {} / {} s )",
        time.numerator(),
        time.denominator()
    )
}

fn format_time_brief(time: RationalTime) -> String {
    let seconds = time.numerator() as f64 / f64::from(time.denominator().max(1));
    let minutes = (seconds / 60.0).floor() as u64;
    let remainder = seconds - minutes as f64 * 60.0;
    format!("{minutes:02}:{remainder:06.3}")
}

fn format_rate(rate: RationalRate) -> String {
    format!("{}/{}", rate.numerator(), rate.denominator())
}

fn relative_project_path(path: &Path, project_dir: &Path) -> Option<String> {
    let relative = path.strip_prefix(project_dir).ok()?;
    portable_relative_path(relative)
}

fn resolve_source_path(source: &str, project_dir: &Path) -> PathBuf {
    let path = Path::new(source);
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        project_dir.join(path)
    }
}

fn read_bounded_source(path: &Path) -> Result<Vec<u8>, String> {
    let metadata = std::fs::metadata(path).map_err(|error| match error.kind() {
        std::io::ErrorKind::NotFound => "file not found".to_owned(),
        std::io::ErrorKind::PermissionDenied => "permission denied".to_owned(),
        _ => "file metadata could not be read".to_owned(),
    })?;
    if !metadata.is_file() {
        return Err("not a regular file".to_owned());
    }
    if metadata.len() > MAX_BUNDLE_SOURCE_BYTES as u64 {
        return Err("source exceeds the bundle file-size limit".to_owned());
    }
    std::fs::read(path).map_err(|error| match error.kind() {
        std::io::ErrorKind::NotFound => "file not found".to_owned(),
        std::io::ErrorKind::PermissionDenied => "permission denied".to_owned(),
        _ => "file could not be read".to_owned(),
    })
}

/// One source file's bytes, or the digest of bytes already known.
///
/// `sync_portable_data` runs on every open and every save. For a large source
/// (a narration WAV, a model) reading and hashing it is most of the sync cost
/// even when its blob is already in the bundle. When the file's identity stamp
/// still matches the digest remembered for it (see `source_digest_cache`) the
/// bytes are not read again: the draft carries only the digest and length and
/// the old bundle's blob is reused. A stamp that moved — size, modified time,
/// and on unix inode and change time — falls back to reading and hashing the
/// file, so a changed source is always re-bundled.
struct SourceBytes {
    bytes: Option<Vec<u8>>,
    digest: String,
    len: usize,
    /// The file the bytes came from; used only if a cached digest turns out to
    /// name a blob the old bundle does not carry after all.
    path: Option<PathBuf>,
}

impl SourceBytes {
    fn from_bytes(bytes: Vec<u8>) -> Self {
        let digest = sha256_hex(&bytes);
        Self {
            len: bytes.len(),
            bytes: Some(bytes),
            digest,
            path: None,
        }
    }

    fn with_path(mut self, path: &Path) -> Self {
        self.path = Some(path.to_path_buf());
        self
    }
}

/// Only files at least this large use the digest cache: below it a read+hash
/// is cheaper than the cache bookkeeping.
const SOURCE_DIGEST_CACHE_THRESHOLD: u64 = 64 * 1024;

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
struct SourceDigestEntry {
    len: u64,
    modified_ns: u128,
    inode: u64,
    changed_ns: i128,
    digest: String,
}

fn source_stamp_key(metadata: &std::fs::Metadata) -> SourceDigestEntry {
    let modified_ns = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    #[cfg(unix)]
    let (inode, changed_ns) = {
        use std::os::unix::fs::MetadataExt;
        (
            metadata.ino(),
            i128::from(metadata.ctime()) * 1_000_000_000 + i128::from(metadata.ctime_nsec()),
        )
    };
    #[cfg(not(unix))]
    let (inode, changed_ns) = (0, 0);
    SourceDigestEntry {
        len: metadata.len(),
        modified_ns,
        inode,
        changed_ns,
        digest: String::new(),
    }
}

fn source_digest_cache() -> &'static Mutex<HashMap<String, SourceDigestEntry>> {
    static CACHE: OnceLock<Mutex<HashMap<String, SourceDigestEntry>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(load_source_digest_cache()))
}

fn source_digest_cache_file() -> Option<PathBuf> {
    let paths = or_platform::host().paths();
    paths.cache_home.map(|root| {
        root.join("opencut-reinforced")
            .join("bundle-source-digests.json")
    })
}

fn load_source_digest_cache() -> HashMap<String, SourceDigestEntry> {
    source_digest_cache_file()
        .and_then(|file| std::fs::read_to_string(file).ok())
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn save_source_digest_cache(cache: &HashMap<String, SourceDigestEntry>) {
    let Some(file) = source_digest_cache_file() else {
        return;
    };
    let Some(parent) = file.parent() else {
        return;
    };
    if std::fs::create_dir_all(parent).is_err() {
        return;
    }
    let Ok(text) = serde_json::to_string(cache) else {
        return;
    };
    let temporary = file.with_extension(format!("json.tmp-{}", std::process::id()));
    if std::fs::write(&temporary, text).is_ok() {
        let _ = std::fs::rename(&temporary, &file);
    }
}

fn source_cache_key(path: &Path) -> String {
    path.canonicalize()
        .unwrap_or_else(|_| path.to_path_buf())
        .to_string_lossy()
        .into_owned()
}

/// Reads one bundle source, reusing the known digest when the file is unchanged.
///
/// A cached digest is only accepted when the file's stamp equals the stamp it
/// was computed for and the old bundle already holds the blob that digest
/// names: otherwise the bytes are read and hashed as before.
fn read_bundle_source(path: &Path) -> Result<SourceBytes, String> {
    let metadata = std::fs::metadata(path).map_err(|error| match error.kind() {
        std::io::ErrorKind::NotFound => "file not found".to_owned(),
        std::io::ErrorKind::PermissionDenied => "permission denied".to_owned(),
        _ => "file metadata could not be read".to_owned(),
    })?;
    if !metadata.is_file() {
        return Err("not a regular file".to_owned());
    }
    if metadata.len() > MAX_BUNDLE_SOURCE_BYTES as u64 {
        return Err("source exceeds the bundle file-size limit".to_owned());
    }
    if metadata.len() >= SOURCE_DIGEST_CACHE_THRESHOLD {
        let key = source_cache_key(path);
        let mut stamp = source_stamp_key(&metadata);
        if let Ok(cache) = source_digest_cache().lock()
            && let Some(entry) = cache.get(&key)
            && entry.len == stamp.len
            && entry.modified_ns == stamp.modified_ns
            && entry.inode == stamp.inode
            && entry.changed_ns == stamp.changed_ns
        {
            return Ok(SourceBytes {
                bytes: None,
                digest: entry.digest.clone(),
                len: entry.len as usize,
                path: Some(path.to_path_buf()),
            });
        }
        stamp.digest.clear();
        // Remember the stamp after hashing below through `remember_source_digest`.
        let bytes = std::fs::read(path).map_err(|error| match error.kind() {
            std::io::ErrorKind::NotFound => "file not found".to_owned(),
            std::io::ErrorKind::PermissionDenied => "permission denied".to_owned(),
            _ => "file could not be read".to_owned(),
        })?;
        let source = SourceBytes::from_bytes(bytes).with_path(path);
        remember_source_digest(&key, &stamp, &source.digest);
        return Ok(source);
    }
    let bytes = std::fs::read(path).map_err(|error| match error.kind() {
        std::io::ErrorKind::NotFound => "file not found".to_owned(),
        std::io::ErrorKind::PermissionDenied => "permission denied".to_owned(),
        _ => "file could not be read".to_owned(),
    })?;
    Ok(SourceBytes::from_bytes(bytes).with_path(path))
}

fn remember_source_digest(key: &str, stamp: &SourceDigestEntry, digest: &str) {
    let Ok(mut cache) = source_digest_cache().lock() else {
        return;
    };
    let entry = SourceDigestEntry {
        digest: digest.to_owned(),
        ..stamp.clone()
    };
    if cache.get(key) == Some(&entry) {
        return;
    }
    // Bound the cache so a long-lived machine does not accumulate every file
    // ever bundled; the newest 512 entries are plenty for a person's projects.
    if cache.len() >= 512 {
        cache.clear();
    }
    cache.insert(key.to_owned(), entry);
    save_source_digest_cache(&cache);
}

fn motion_dependency_paths(bytes: &[u8]) -> Vec<String> {
    let Ok(value) = serde_json::from_slice::<Value>(bytes) else {
        return Vec::new();
    };
    let Some(assets) = value.get("assets").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut paths = Vec::new();
    for asset in assets {
        let Some(path) = asset.get("path").and_then(Value::as_str) else {
            continue;
        };
        if let Some(clean) = sanitize_relative_ref(path)
            && !paths.contains(&clean)
        {
            paths.push(clean);
        }
    }
    paths
}

fn gltf_dependency_paths(bytes: &[u8]) -> Vec<String> {
    let Ok(value) = serde_json::from_slice::<Value>(bytes) else {
        return Vec::new();
    };
    let mut paths = Vec::new();
    for section in ["buffers", "images"] {
        if let Some(items) = value.get(section).and_then(Value::as_array) {
            for item in items {
                let Some(uri) = item.get("uri").and_then(Value::as_str) else {
                    continue;
                };
                if uri.starts_with("data:") || uri.starts_with("http:") || uri.starts_with("https:")
                {
                    continue;
                }
                if let Some(clean) = sanitize_relative_ref(uri)
                    && !paths.contains(&clean)
                {
                    paths.push(clean);
                }
            }
        }
    }
    paths
}

/// External files referenced by an imported model: glTF sidecars, or an OBJ's
/// material libraries and the texture maps those libraries name.
fn model_dependency_paths(model_path: &Path, model_name: &str, bytes: &[u8]) -> Vec<String> {
    if model_name.ends_with(".gltf") {
        return gltf_dependency_paths(bytes);
    }
    if !model_name.ends_with(".obj") {
        return Vec::new();
    }
    let Ok(text) = std::str::from_utf8(bytes) else {
        return Vec::new();
    };
    let parent = model_path.parent().unwrap_or_else(|| Path::new("."));
    let mut paths: Vec<String> = Vec::new();
    let mut push = |candidate: &str| {
        if let Some(clean) = sanitize_relative_ref(candidate)
            && !paths.contains(&clean)
        {
            paths.push(clean);
        }
    };
    for line in text.lines() {
        let Some(rest) = line.trim_start().strip_prefix("mtllib ") else {
            continue;
        };
        let mtl_name = rest.trim();
        push(mtl_name);
        let mtl_path = parent.join(mtl_name);
        let Ok(mtl_text) = std::fs::read_to_string(&mtl_path) else {
            continue;
        };
        let mtl_dir = mtl_path
            .parent()
            .and_then(|dir| dir.strip_prefix(parent).ok())
            .unwrap_or_else(|| Path::new(""));
        for mtl_line in mtl_text.lines() {
            let line = mtl_line.trim_start();
            for keyword in [
                "map_Kd", "map_Ka", "map_Ks", "map_Ns", "map_d", "map_Bump", "map_Pr", "map_Pm",
                "bump", "norm", "map_Ke",
            ] {
                if let Some(rest) = line.strip_prefix(keyword)
                    && rest.starts_with(char::is_whitespace)
                {
                    let file = rest.split_whitespace().last().unwrap_or("");
                    if !file.is_empty() {
                        let combined = mtl_dir.join(file);
                        let candidate = combined.to_string_lossy().replace('\\', "/");
                        if sanitize_relative_ref(&candidate).is_some() {
                            push(&candidate);
                        } else {
                            push(file);
                        }
                    }
                }
            }
        }
    }
    paths
}

// ---------------------------------------------------------------------------
// Bundle builder
// ---------------------------------------------------------------------------

struct SourceDraft {
    entry: BundleSourceEntry,
    /// `None` when the digest came from the cache and the old bundle's blob is
    /// reused (see `SourceBytes`).
    bytes: Option<Vec<u8>>,
    path: Option<PathBuf>,
}

struct BundleBuilder<'a> {
    old: Option<&'a AuthoringBundle>,
    sources: BTreeMap<String, SourceDraft>,
    used_paths: HashSet<String>,
    relationships: Vec<BundleRelationship>,
    missing: Vec<BundleMissingDependency>,
    external_media: Vec<BundleExternalMedia>,
    total_bytes: usize,
    omitted: HashSet<String>,
}

impl<'a> BundleBuilder<'a> {
    fn new(_project_dir: &'a Path, old: Option<&'a AuthoringBundle>) -> Self {
        Self {
            old,
            sources: BTreeMap::new(),
            used_paths: HashSet::new(),
            relationships: Vec::new(),
            missing: Vec::new(),
            external_media: Vec::new(),
            total_bytes: 0,
            omitted: HashSet::new(),
        }
    }

    fn old_source_by_id(&self, id: &str) -> Option<&BundleSourceEntry> {
        self.old?
            .manifest
            .sources
            .iter()
            .find(|entry| entry.id == id)
    }

    fn old_source_for_media(
        &self,
        media_id: MediaId,
        kind: BundleSourceKind,
    ) -> Option<&BundleSourceEntry> {
        let old = self.old?;
        let source_ids: Vec<&str> = old
            .manifest
            .relationships
            .iter()
            .filter(|relation| relation.media_id == Some(media_id))
            .filter_map(|relation| {
                let entry = old
                    .manifest
                    .sources
                    .iter()
                    .find(|entry| entry.id == relation.source_id)?;
                (entry.kind == kind).then_some(entry.id.as_str())
            })
            .collect();
        let first = source_ids.first()?;
        old.manifest.sources.iter().find(|entry| entry.id == *first)
    }

    fn old_source_by_path(&self, kind: BundleSourceKind, path: &str) -> Option<&BundleSourceEntry> {
        self.old?
            .manifest
            .sources
            .iter()
            .find(|entry| entry.kind == kind && entry.path == path)
    }

    fn add_missing(
        &mut self,
        source_id: Option<String>,
        media_id: Option<MediaId>,
        path: String,
        kind: &str,
        reason: &str,
    ) {
        if self.missing.len() >= MAX_BUNDLE_MISSING {
            return;
        }
        let key = format!(
            "{}|{}|{}|{}",
            source_id.as_deref().unwrap_or(""),
            media_id.map(|id| id.to_string()).unwrap_or_default(),
            path,
            kind
        );
        if !self.omitted.insert(key) {
            return;
        }
        let path = excerpt(&path, 240);
        self.missing.push(BundleMissingDependency {
            source_id,
            media_id,
            path,
            kind: kind.to_owned(),
            reason: excerpt(reason, 480),
        });
    }

    fn allocate_path(&mut self, preferred: &str) -> String {
        let safe = sanitize_relative_ref(preferred).unwrap_or_else(|| {
            format!(
                "sources/{preferred}",
                preferred = sanitize_component(preferred)
            )
        });
        if !self.used_paths.contains(&safe) {
            self.used_paths.insert(safe.clone());
            return safe;
        }
        let (stem, extension) = match safe.rsplit_once('.') {
            Some((stem, extension)) if !stem.is_empty() => {
                (stem.to_owned(), format!(".{extension}"))
            }
            _ => (safe.clone(), String::new()),
        };
        for index in 2..=10_000u32 {
            let candidate = format!("{stem}-{index}{extension}");
            if !self.used_paths.contains(&candidate) {
                self.used_paths.insert(candidate.clone());
                return candidate;
            }
        }
        let fallback = format!("{stem}-{}", sha256_hex(safe.as_bytes()));
        self.used_paths.insert(fallback.clone());
        fallback
    }

    fn add_source(
        &mut self,
        id: String,
        kind: BundleSourceKind,
        preferred_path: &str,
        source: SourceBytes,
        role: Option<BundleRelationRole>,
        media_id: Option<MediaId>,
    ) -> Option<String> {
        let len = source.len;
        if len > MAX_BUNDLE_SOURCE_BYTES {
            self.add_missing(
                Some(id),
                media_id,
                preferred_path.to_owned(),
                kind.wire_name(),
                "source exceeds the bundle file-size limit",
            );
            return None;
        }
        if self.sources.len() >= MAX_BUNDLE_SOURCES && !self.sources.contains_key(&id) {
            self.add_missing(
                Some(id),
                media_id,
                preferred_path.to_owned(),
                kind.wire_name(),
                "bundle source count limit reached",
            );
            return None;
        }
        let existing_bytes = self
            .sources
            .get(&id)
            .map(|draft| draft.entry.size_bytes as usize)
            .unwrap_or(0);
        if self.total_bytes.saturating_sub(existing_bytes) + len > MAX_BUNDLE_TOTAL_SOURCE_BYTES {
            self.add_missing(
                Some(id),
                media_id,
                preferred_path.to_owned(),
                kind.wire_name(),
                "bundle total source byte limit reached",
            );
            return None;
        }
        let digest = source.digest.clone();
        let bytes = source.bytes;
        let path = source.path;
        let old_matching = self
            .old_source_by_id(&id)
            .filter(|old| old.kind == kind && old.digest == digest && old.is_valid())
            .cloned();
        let entry = if let Some(existing) = self.sources.get_mut(&id) {
            if existing.entry.digest != digest || existing.entry.size_bytes != len as u64 {
                existing.bytes = bytes;
                existing.path = path;
                existing.entry.digest = digest.clone();
                existing.entry.size_bytes = len as u64;
            }
            existing.entry.clone()
        } else if let Some(old) = old_matching.filter(|old| !self.used_paths.contains(&old.path)) {
            self.used_paths.insert(old.path.clone());
            self.total_bytes += len;
            self.sources.insert(
                id.clone(),
                SourceDraft {
                    entry: old.clone(),
                    bytes,
                    path,
                },
            );
            old
        } else {
            let preferred = if id.is_empty() {
                String::new()
            } else {
                preferred_path.to_owned()
            };
            let path_str = self.allocate_path(&preferred);
            let entry = BundleSourceEntry {
                id: id.clone(),
                kind,
                path: path_str,
                digest,
                size_bytes: len as u64,
            };
            self.total_bytes += len;
            self.sources.insert(
                id.clone(),
                SourceDraft {
                    entry: entry.clone(),
                    bytes,
                    path,
                },
            );
            entry
        };
        if let (Some(role), Some(media_id)) = (role, media_id) {
            self.add_relationship(&entry.id, media_id, role);
        }
        Some(entry.id)
    }

    fn add_relationship(&mut self, source_id: &str, media_id: MediaId, role: BundleRelationRole) {
        if self.relationships.iter().any(|relation| {
            relation.source_id == source_id
                && relation.media_id == Some(media_id)
                && relation.role == role
        }) {
            return;
        }
        if self.relationships.len() >= MAX_BUNDLE_SOURCES.saturating_mul(4) {
            return;
        }
        self.relationships.push(BundleRelationship {
            source_id: source_id.to_owned(),
            media_id: Some(media_id),
            clip_ids: Vec::new(),
            role,
        });
    }

    fn preserve_old_media_sources(
        &mut self,
        media_id: MediaId,
        kind_filter: Option<BundleSourceKind>,
    ) {
        let Some(old) = self.old else {
            return;
        };
        let source_ids: Vec<String> = old
            .manifest
            .relationships
            .iter()
            .filter(|relation| relation.media_id == Some(media_id))
            .filter_map(|relation| {
                let source = old
                    .manifest
                    .sources
                    .iter()
                    .find(|entry| entry.id == relation.source_id)?;
                if kind_filter.is_some_and(|wanted| source.kind != wanted) {
                    return None;
                }
                Some((relation.source_id.clone(), relation.role, source.clone()))
            })
            .map(|(id, _, _)| id)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        for source_id in source_ids {
            let Some(source) = old
                .manifest
                .sources
                .iter()
                .find(|entry| entry.id == source_id)
            else {
                continue;
            };
            if self.sources.contains_key(&source_id) {
                if let Some(role) = old
                    .manifest
                    .relationships
                    .iter()
                    .find(|relation| {
                        relation.source_id == source_id && relation.media_id == Some(media_id)
                    })
                    .map(|relation| relation.role)
                {
                    self.add_relationship(&source_id, media_id, role);
                }
                continue;
            }
            match old.source_bytes(source) {
                Ok(bytes) => {
                    let role = old
                        .manifest
                        .relationships
                        .iter()
                        .find(|relation| {
                            relation.source_id == source_id && relation.media_id == Some(media_id)
                        })
                        .map(|relation| relation.role)
                        .unwrap_or(BundleRelationRole::GeneratedSource);
                    let _ = self.add_source(
                        source_id.clone(),
                        source.kind,
                        &source.path,
                        SourceBytes::from_bytes(bytes),
                        Some(role),
                        Some(media_id),
                    );
                }
                Err(_) => self.add_missing(
                    Some(source_id.clone()),
                    Some(media_id),
                    source.path.clone(),
                    source.kind.wire_name(),
                    "the previously bundled source blob is missing or corrupt",
                ),
            }
        }
    }
}

fn collect_clip_media_usage(document: &ProjectDocument) -> HashMap<MediaId, Vec<ClipId>> {
    clips_by_media(document)
}

fn collect_bundle(
    document: &ProjectDocument,
    project_dir: &Path,
) -> Result<(AuthoringBundle, HashMap<MediaId, Vec<ClipId>>), PortableError> {
    let old_bundle = document.authoring_bundle();
    let old_media_ids = clips_by_media(document);
    let mut builder = BundleBuilder::new(project_dir, old_bundle);
    let clips = collect_clip_media_usage(document);

    // Integrity guard: never let a source path climb out of the project or the
    // bundle's own portable namespace.
    for shader in document.shaders() {
        let id = format!("shader:{}", shader.id());
        let file_name = format!(
            "{}-{}.wgsl",
            sanitize_component(shader.name()),
            &shader.id().to_string()[..8.min(shader.id().to_string().len())]
        );
        let path = format!("sources/shaders/{file_name}");
        let id = builder
            .add_source(
                id,
                BundleSourceKind::Shader,
                &path,
                SourceBytes::from_bytes(shader.source().as_bytes().to_vec()),
                None,
                None,
            )
            .unwrap_or_default();
        let _ = id;
    }

    // Animation / curves / keyframes are project-embedded, but a portable source
    // copy is useful for an agent reading the bundle without parsing the whole
    // `.orproj`; it also makes their identity part of the bundle checksum.
    let animation_bytes = animation_definitions(document)?;
    if let Some(bytes) = animation_bytes {
        builder.add_source(
            "animation:timeline".to_owned(),
            BundleSourceKind::Animation,
            "sources/animation/timeline.json",
            SourceBytes::from_bytes(bytes),
            None,
            None,
        );
    }

    for item in document.media_items() {
        let media_id = item.id();
        let clip_ids = clips.get(&media_id).cloned().unwrap_or_default();
        if let Some((relative, source_path)) = item.project_owned_media_file(project_dir) {
            let source_id = format!("media:{media_id}");
            let preferred = format!("sources/{relative}");
            match read_bundle_source(&source_path) {
                Ok(bytes) => {
                    let _ = builder.add_source(
                        source_id,
                        BundleSourceKind::Media,
                        &preferred,
                        bytes,
                        Some(BundleRelationRole::Dependency),
                        Some(media_id),
                    );
                }
                Err(reason) => {
                    preserve_old_or_missing(
                        &mut builder,
                        media_id,
                        BundleSourceKind::Media,
                        &source_id,
                        &relative,
                        &reason,
                    );
                }
            }
            continue;
        }
        match item.source() {
            MediaSourceRef::Scene3d { scene } => {
                let source_id = format!("scene3d:{media_id}");
                let path = format!("sources/scene3d/{media_id}.or3d.json");
                if builder
                    .add_source(
                        source_id.clone(),
                        BundleSourceKind::Scene3d,
                        &path,
                        SourceBytes::from_bytes(scene.as_bytes().to_vec()),
                        Some(BundleRelationRole::Scene3dDocument),
                        Some(media_id),
                    )
                    .is_none()
                {
                    continue;
                }
                let document3d = match Scene3dDocument::parse(scene) {
                    Ok(value) => value,
                    Err(_) => continue,
                };
                for (object, _) in document3d.walk() {
                    let Some(model) = object.model.as_deref() else {
                        continue;
                    };
                    let Some(clean_model) = sanitize_relative_ref(model) else {
                        builder.add_missing(
                            Some(source_id.clone()),
                            Some(media_id),
                            model.to_owned(),
                            "model",
                            "the 3D model path is not portable",
                        );
                        continue;
                    };
                    let model_path = project_dir.join(&clean_model);
                    let preferred = format!("sources/models/{clean_model}");
                    let model_key = format!("model:{clean_model}");
                    match read_bounded_source(&model_path) {
                        Ok(bytes) => {
                            if builder
                                .add_source(
                                    model_key.clone(),
                                    BundleSourceKind::Model,
                                    &preferred,
                                    SourceBytes::from_bytes(bytes),
                                    Some(BundleRelationRole::Dependency),
                                    Some(media_id),
                                )
                                .is_some()
                            {
                                // A `.gltf` or `.obj` can name sidecar files. The model
                                // source is always read whole (it is parsed here), so its
                                // draft carries the bytes.
                                if let Some(entry) = builder
                                    .sources
                                    .get(&format!("model:{clean_model}"))
                                    .and_then(|draft| draft.bytes.clone())
                                {
                                    for dependency in
                                        model_dependency_paths(&model_path, &clean_model, &entry)
                                    {
                                        let dependency_path = project_dir
                                            .join(&clean_model)
                                            .parent()
                                            .map(|parent| parent.join(&dependency))
                                            .unwrap_or_else(|| project_dir.join(&dependency));
                                        let preferred_dep = format!(
                                            "sources/models/{}/{}",
                                            clean_model, dependency
                                        );
                                        let key = format!("modeldep:{clean_model}:{dependency}");
                                        match read_bundle_source(&dependency_path) {
                                            Ok(bytes) => {
                                                builder.add_source(
                                                    key,
                                                    BundleSourceKind::Dependency,
                                                    &preferred_dep,
                                                    bytes,
                                                    Some(BundleRelationRole::Dependency),
                                                    Some(media_id),
                                                );
                                            }
                                            Err(reason) => builder.add_missing(
                                                Some(source_id.clone()),
                                                Some(media_id),
                                                dependency,
                                                "model_dependency",
                                                &reason,
                                            ),
                                        }
                                    }
                                }
                            }
                        }
                        Err(reason) => {
                            if let Some(old) = builder
                                .old_source_by_path(BundleSourceKind::Model, &preferred)
                                .cloned()
                            {
                                match builder
                                    .old
                                    .and_then(|bundle| bundle.source_bytes(&old).ok())
                                {
                                    Some(bytes) => {
                                        let _ = builder.add_source(
                                            old.id.clone(),
                                            BundleSourceKind::Model,
                                            &old.path,
                                            SourceBytes::from_bytes(bytes),
                                            Some(BundleRelationRole::Dependency),
                                            Some(media_id),
                                        );
                                    }
                                    None => builder.add_missing(
                                        Some(source_id.clone()),
                                        Some(media_id),
                                        clean_model.clone(),
                                        "model",
                                        "the previously bundled model is unreadable",
                                    ),
                                }
                            } else {
                                builder.add_missing(
                                    Some(source_id.clone()),
                                    Some(media_id),
                                    clean_model.clone(),
                                    "model",
                                    &format!("the 3D model could not be read: {reason}"),
                                );
                                builder.preserve_old_media_sources(
                                    media_id,
                                    Some(BundleSourceKind::Model),
                                );
                            }
                        }
                    }
                }
                for (object, _) in document3d.walk() {
                    let Some(material) = &object.material else {
                        continue;
                    };
                    for texture in [
                        material.base_color_texture.as_deref(),
                        material.metallic_roughness_texture.as_deref(),
                        material.normal_texture.as_deref(),
                        material.emissive_texture.as_deref(),
                    ]
                    .into_iter()
                    .flatten()
                    {
                        let Some(clean_texture) = sanitize_relative_ref(texture) else {
                            builder.add_missing(
                                Some(source_id.clone()),
                                Some(media_id),
                                texture.to_owned(),
                                "scene_texture",
                                "the texture path is not portable",
                            );
                            continue;
                        };
                        let texture_path = project_dir.join(&clean_texture);
                        let preferred = format!("sources/textures/{clean_texture}");
                        let key = format!("texture:{clean_texture}");
                        match read_bundle_source(&texture_path) {
                            Ok(bytes) => {
                                builder.add_source(
                                    key,
                                    BundleSourceKind::Dependency,
                                    &preferred,
                                    bytes,
                                    Some(BundleRelationRole::Dependency),
                                    Some(media_id),
                                );
                            }
                            Err(reason) => builder.add_missing(
                                Some(source_id.clone()),
                                Some(media_id),
                                clean_texture,
                                "scene_texture",
                                &reason,
                            ),
                        }
                    }
                }
            }
            MediaSourceRef::FileUri { .. } | MediaSourceRef::AndroidSafDocumentUri { .. } => {
                // A generated asset's source is recorded in its media metadata;
                // a composition ledger link is also honoured below.
                if let Some(generation) = item.generation()
                    && let Some(source_ref) = generation.source.as_deref()
                {
                    let source_kind = match generation.kind {
                        MediaGenerationKind::Code => BundleSourceKind::Script,
                        MediaGenerationKind::Scene
                        | MediaGenerationKind::Draft
                        | MediaGenerationKind::Asset => BundleSourceKind::MotionScene,
                    };
                    let source_path = resolve_source_path(source_ref, project_dir);
                    let preferred_dir = match source_kind {
                        BundleSourceKind::Script => "sources/scripts",
                        _ => "sources/motion",
                    };
                    let file_name = display_file_name(&source_path);
                    let preferred = format!("{preferred_dir}/{file_name}");
                    let source_id = format!("source:{}:{media_id}", source_kind.wire_name());
                    match read_bounded_source(&source_path) {
                        Ok(bytes) => {
                            if builder
                                .add_source(
                                    source_id.clone(),
                                    source_kind,
                                    &preferred,
                                    SourceBytes::from_bytes(bytes.clone()),
                                    Some(BundleRelationRole::GeneratedSource),
                                    Some(media_id),
                                )
                                .is_some()
                                && source_kind == BundleSourceKind::MotionScene
                            {
                                for dependency in motion_dependency_paths(&bytes) {
                                    let dependency_path = source_path
                                        .parent()
                                        .map(|parent| parent.join(&dependency))
                                        .unwrap_or_else(|| project_dir.join(&dependency));
                                    let preferred_dep = format!(
                                        "sources/motion/deps/{}/{}",
                                        sanitize_component(&file_name),
                                        dependency
                                    );
                                    let key = format!("motiondep:{media_id}:{dependency}");
                                    match read_bundle_source(&dependency_path) {
                                        Ok(dep_bytes) => {
                                            builder.add_source(
                                                key,
                                                BundleSourceKind::Dependency,
                                                &preferred_dep,
                                                dep_bytes,
                                                Some(BundleRelationRole::Dependency),
                                                Some(media_id),
                                            );
                                        }
                                        Err(reason) => builder.add_missing(
                                            Some(source_id.clone()),
                                            Some(media_id),
                                            dependency,
                                            "motion_dependency",
                                            &reason,
                                        ),
                                    }
                                }
                            }
                        }
                        Err(reason) => {
                            if !preserve_old_or_missing(
                                &mut builder,
                                media_id,
                                source_kind,
                                &source_id,
                                &file_name,
                                &reason,
                            ) {
                                // The helper already recorded the missing entry or
                                // copied the old source when one existed.
                            }
                        }
                    }
                }
                let _ = clip_ids;
            }
            MediaSourceRef::ProjectFile { .. } => {
                // Handled above by `project_owned_media_file`; an invalid
                // project_file is already rejected by MediaItem validation.
            }
        }
    }

    // Composition links beside the project keep the scene/code relationship even
    // when old media rows predate per-media generation metadata.
    let ledger_path = project_dir.join(COMPOSITION_LEDGER_FILE);
    match load_ledger(&ledger_path) {
        Ok(ledger) => {
            for link in &ledger.links {
                let Ok(media_id) = link.media_id().parse::<MediaId>() else {
                    continue;
                };
                let source_path = link.resolved_source(project_dir);
                let source_kind = match link.source_kind() {
                    CompositionSourceKind::Scene => BundleSourceKind::MotionScene,
                    CompositionSourceKind::Code => BundleSourceKind::Script,
                };
                let source_id = format!("link:{}:{media_id}", link.id());
                let preferred_dir = match source_kind {
                    BundleSourceKind::Script => "sources/scripts",
                    _ => "sources/motion",
                };
                let file_name = display_file_name(&source_path);
                let preferred = format!("{preferred_dir}/{file_name}");
                match read_bounded_source(&source_path) {
                    Ok(bytes) => {
                        if builder
                            .add_source(
                                source_id.clone(),
                                source_kind,
                                &preferred,
                                SourceBytes::from_bytes(bytes.clone()),
                                Some(BundleRelationRole::GeneratedSource),
                                Some(media_id),
                            )
                            .is_some()
                        {
                            if source_kind == BundleSourceKind::MotionScene {
                                for dependency in motion_dependency_paths(&bytes) {
                                    let dependency_path = source_path
                                        .parent()
                                        .map(|parent| parent.join(&dependency))
                                        .unwrap_or_else(|| project_dir.join(&dependency));
                                    let preferred_dep = format!(
                                        "sources/motion/deps/{}/{}",
                                        sanitize_component(&file_name),
                                        dependency
                                    );
                                    let key = format!("ledgerdep:{}:{dependency}", link.id());
                                    match read_bundle_source(&dependency_path) {
                                        Ok(dep_bytes) => {
                                            builder.add_source(
                                                key,
                                                BundleSourceKind::Dependency,
                                                &preferred_dep,
                                                dep_bytes,
                                                Some(BundleRelationRole::Dependency),
                                                Some(media_id),
                                            );
                                        }
                                        Err(reason) => builder.add_missing(
                                            Some(source_id.clone()),
                                            Some(media_id),
                                            dependency,
                                            "motion_dependency",
                                            &reason,
                                        ),
                                    }
                                }
                            }
                            for dependency in link.dependencies() {
                                let dependency_path = source_path
                                    .parent()
                                    .map(|parent| parent.join(dependency.path()))
                                    .unwrap_or_else(|| project_dir.join(dependency.path()));
                                if dependency_path
                                    .canonicalize()
                                    .ok()
                                    .zip(source_path.canonicalize().ok())
                                    .is_some_and(|(dependency, source)| dependency == source)
                                {
                                    continue;
                                }
                                let preferred_dep = format!(
                                    "sources/deps/{}/{}",
                                    sanitize_component(&file_name),
                                    dependency.path()
                                );
                                let key = format!("linkdep:{}:{}", link.id(), dependency.path());
                                match read_bundle_source(&dependency_path) {
                                    Ok(dep_bytes) => {
                                        builder.add_source(
                                            key,
                                            BundleSourceKind::Dependency,
                                            &preferred_dep,
                                            dep_bytes,
                                            Some(BundleRelationRole::Dependency),
                                            Some(media_id),
                                        );
                                    }
                                    Err(reason) => builder.add_missing(
                                        Some(source_id.clone()),
                                        Some(media_id),
                                        dependency.path().to_owned(),
                                        "link_dependency",
                                        &reason,
                                    ),
                                }
                            }
                        }
                    }
                    Err(reason) => {
                        preserve_old_or_missing(
                            &mut builder,
                            media_id,
                            source_kind,
                            &source_id,
                            &file_name,
                            &reason,
                        );
                    }
                }
            }
        }
        Err(_) if ledger_path.exists() => {
            builder.add_missing(
                None,
                None,
                COMPOSITION_LEDGER_FILE.to_owned(),
                "composition_ledger",
                "the composition ledger is unreadable",
            );
        }
        Err(_) => {}
    }

    // Preserve old sources for media that still has a relationship but whose
    // external file is gone (moved project on another machine).
    if let Some(old) = old_bundle {
        let current_media: BTreeSet<String> = document
            .media_items()
            .iter()
            .map(|item| item.id().to_string())
            .collect();
        let mut preserved_media: BTreeSet<String> = BTreeSet::new();
        for relationship in &old.manifest.relationships {
            let Some(media_id) = relationship.media_id else {
                continue;
            };
            let media_key = media_id.to_string();
            if !current_media.contains(&media_key) || !preserved_media.insert(media_key) {
                continue;
            }
            let Some(source) = old
                .manifest
                .sources
                .iter()
                .find(|entry| entry.id == relationship.source_id)
            else {
                continue;
            };
            if matches!(
                source.kind,
                BundleSourceKind::Shader | BundleSourceKind::Animation
            ) || matches!(source.kind, BundleSourceKind::Scene3d)
            {
                continue;
            }
            let already_linked = builder.relationships.iter().any(|candidate| {
                candidate.source_id == relationship.source_id
                    && candidate.media_id == Some(media_id)
            });
            if already_linked || builder.sources.contains_key(&source.id) {
                continue;
            }
            builder.preserve_old_media_sources(media_id, None);
        }
    }

    // External media manifest: everything the project names but does not embed.
    for item in document.media_items() {
        if matches!(item.source(), MediaSourceRef::Scene3d { .. }) {
            continue;
        }
        // Project-owned audio is packaged as a Media source above, including
        // when its bytes are missing and recorded as a missing dependency.
        if item
            .project_owned_media_relative_path(project_dir)
            .is_some()
            || matches!(item.source(), MediaSourceRef::ProjectFile { .. })
        {
            continue;
        }
        let media_id = item.id();
        let source_id = builder
            .relationships
            .iter()
            .find(|relation| {
                relation.media_id == Some(media_id)
                    && relation.role != BundleRelationRole::Dependency
            })
            .map(|relation| relation.source_id.clone());
        let role = if source_id.is_some() || item.generation().is_some() {
            "generated_render"
        } else {
            "external_media"
        };
        let project_relative = item
            .source()
            .to_file_path()
            .ok()
            .and_then(|path| relative_project_path(&path, project_dir));
        if builder.external_media.len() < MAX_BUNDLE_EXTERNAL_MEDIA {
            builder.external_media.push(BundleExternalMedia {
                media_id,
                name: excerpt(&media_label(item), 240),
                role: role.to_owned(),
                source_id,
                project_relative,
                bundled: false,
            });
        }
    }
    builder
        .external_media
        .sort_by_key(|left| left.media_id.to_string());

    // Fill clip ids from the current timeline.
    for relationship in &mut builder.relationships {
        if let Some(media_id) = relationship.media_id {
            relationship.clip_ids = clips.get(&media_id).cloned().unwrap_or_default();
            relationship.clip_ids.sort_by_key(ToString::to_string);
            relationship.clip_ids.dedup();
        }
    }
    builder.relationships.sort_by(|left, right| {
        left.source_id
            .cmp(&right.source_id)
            .then_with(|| {
                left.media_id
                    .map(|id| id.to_string())
                    .cmp(&right.media_id.map(|id| id.to_string()))
            })
            .then_with(|| left.role.cmp(&right.role))
    });
    builder.relationships.dedup();

    let mut sources: Vec<SourceDraft> = builder.sources.into_values().collect();
    sources.sort_by(|left, right| left.entry.id.cmp(&right.entry.id));
    let mut blobs: BTreeMap<String, BundleBlob> = BTreeMap::new();
    let mut total_bytes = 0usize;
    let mut entries = Vec::new();
    for draft in sources {
        let digest = draft.entry.digest.clone();
        if !blobs.contains_key(&digest) {
            if let Some(previous) = old_bundle.and_then(|bundle| bundle.blobs.get(&digest))
                && previous.bytes == draft.entry.size_bytes
            {
                blobs.insert(digest.clone(), previous.clone());
            } else {
                let bytes = match draft.bytes {
                    Some(bytes) => bytes,
                    // The digest came from the cache, but the old bundle carries
                    // no blob for it (or a different size): read the file so the
                    // blob is freshly compressed from its real bytes.
                    None => {
                        let path = draft
                            .path
                            .clone()
                            .ok_or_else(|| PortableError::MissingBlob(digest.clone()))?;
                        read_bounded_source(&path)
                            .map_err(|_| PortableError::MissingBlob(digest.clone()))?
                    }
                };
                blobs.insert(digest.clone(), compress_bytes(&bytes)?);
            }
        }
        total_bytes = total_bytes.saturating_add(draft.entry.size_bytes as usize);
        entries.push(draft.entry);
    }

    let mut manifest = BundleManifest {
        sources: entries,
        relationships: builder.relationships,
        missing_dependencies: builder.missing,
        external_media: builder.external_media,
        content_hash: String::new(),
    };
    manifest.missing_dependencies.sort_by(|left, right| {
        left.media_id
            .map(|id| id.to_string())
            .cmp(&right.media_id.map(|id| id.to_string()))
            .then_with(|| left.path.cmp(&right.path))
            .then_with(|| left.kind.cmp(&right.kind))
    });
    manifest.content_hash = bundle_content_hash(&manifest)?;
    let bundle = AuthoringBundle {
        format: AUTHORING_BUNDLE_FORMAT.to_owned(),
        schema_version: CURRENT_AUTHORING_BUNDLE_SCHEMA_VERSION,
        manifest,
        blobs,
    };
    bundle.validate()?;
    let _ = total_bytes;
    let _ = old_media_ids;
    Ok((bundle, clips))
}

fn preserve_old_or_missing(
    builder: &mut BundleBuilder<'_>,
    media_id: MediaId,
    source_kind: BundleSourceKind,
    source_id: &str,
    file_name: &str,
    reason: &str,
) -> bool {
    if let Some(old) = builder.old_source_for_media(media_id, source_kind).cloned()
        && let Some(bytes) = builder
            .old
            .and_then(|bundle| bundle.source_bytes(&old).ok())
    {
        let _ = builder.add_source(
            old.id.clone(),
            old.kind,
            &old.path,
            SourceBytes::from_bytes(bytes),
            Some(BundleRelationRole::GeneratedSource),
            Some(media_id),
        );
        builder.preserve_old_media_sources(media_id, Some(BundleSourceKind::Dependency));
        return true;
    }
    if let Some(old_bundle) = builder.old {
        let old_relation_exists = old_bundle
            .manifest
            .relationships
            .iter()
            .any(|relation| relation.media_id == Some(media_id));
        if old_relation_exists {
            builder.preserve_old_media_sources(media_id, None);
            return true;
        }
    }
    builder.add_missing(
        Some(source_id.to_owned()),
        Some(media_id),
        file_name.to_owned(),
        source_kind.wire_name(),
        reason,
    );
    false
}

pub(crate) fn animation_definitions(
    document: &ProjectDocument,
) -> Result<Option<Vec<u8>>, PortableError> {
    let mut clips: Vec<Value> = Vec::new();
    let mut collect =
        |timeline: &crate::ProjectTimeline, scope: &str| -> Result<(), PortableError> {
            for track in timeline.tracks() {
                for clip in track.clips() {
                    let ClipSettings::Visual(settings) = clip.settings() else {
                        continue;
                    };
                    let has_animation = !settings.animation.is_empty();
                    let has_curves = settings
                        .curves
                        .as_ref()
                        .is_some_and(|curves| !curves.is_identity());
                    let has_transition =
                        settings.transition_in.is_some() || settings.transition_out.is_some();
                    if !has_animation && !has_curves && !has_transition {
                        continue;
                    }
                    let animation = serde_json::to_value(&settings.animation)
                        .map_err(|_| PortableError::InvalidField)?;
                    let curves = settings
                        .curves
                        .as_ref()
                        .map(|curves| serde_json::to_value(curves).unwrap_or(Value::Null));
                    clips.push(serde_json::json!({
                        "scope": scope,
                        "track_id": track.id(),
                        "clip_id": clip.id(),
                        "start": clip.timeline_start(),
                        "duration": clip.timeline_duration(),
                        "animation": animation,
                        "curves": curves,
                        "transition_in": transition_summary(&settings.transition_in),
                        "transition_out": transition_summary(&settings.transition_out),
                    }));
                }
            }
            Ok(())
        };
    collect(document.timeline(), "root")?;
    for sequence in document.sequences() {
        collect(sequence.timeline(), &format!("sequence:{}", sequence.id()))?;
    }
    if clips.is_empty() {
        return Ok(None);
    }
    let value = serde_json::json!({
        "format": "or-animation-definitions",
        "schema_version": 1,
        "clips": clips,
    });
    serde_json::to_vec_pretty(&value)
        .map(Some)
        .map_err(|_| PortableError::InvalidField)
}

pub(crate) fn bundle_content_hash(manifest: &BundleManifest) -> Result<String, PortableError> {
    let mut copy = manifest.clone();
    copy.content_hash.clear();
    let bytes = serde_json::to_vec(&copy).map_err(|_| PortableError::InvalidField)?;
    Ok(sha256_hex(&bytes))
}

fn source_hash(
    document: &ProjectDocument,
    bundle: Option<&AuthoringBundle>,
    manual_notes: &str,
) -> Result<String, PortableError> {
    let sessions = document.assistant_sessions();
    let sessions_digest = if sessions.is_empty() {
        String::new()
    } else {
        let bytes = serde_json::to_vec(sessions).map_err(|_| PortableError::InvalidField)?;
        sha256_hex(&bytes)
    };
    let mut payload = document.portable_source_payload()?;
    normalize_bundle_media_payload(&mut payload, bundle);
    let value = serde_json::json!({
        "project": payload,
        "manual_notes": manual_notes,
        "sessions_digest": sessions_digest,
        "bundle_content_hash": bundle.map(|bundle| bundle.manifest.content_hash.clone()),
    });
    let bytes = serde_json::to_vec(&value).map_err(|_| PortableError::InvalidField)?;
    Ok(sha256_hex(&bytes))
}

/// Project-owned media is hashed by its relative `project_file` name, never by
/// the machine-specific path a live session resolved it to. Otherwise moving a
/// project changes its Agent Context hash even though every source moved with it.
fn normalize_bundle_media_payload(
    payload: &mut serde_json::Value,
    bundle: Option<&AuthoringBundle>,
) {
    let Some(bundle) = bundle else {
        return;
    };
    let mut media_paths: HashMap<String, String> = HashMap::new();
    for relation in &bundle.manifest.relationships {
        let Some(media_id) = relation.media_id else {
            continue;
        };
        let Some(entry) = bundle
            .manifest
            .sources
            .iter()
            .find(|source| source.id == relation.source_id)
        else {
            continue;
        };
        if entry.kind != BundleSourceKind::Media {
            continue;
        }
        if let Some(relative) = entry.path.strip_prefix("sources/")
            && is_valid_project_media_path(relative)
        {
            media_paths.insert(media_id.to_string(), relative.to_owned());
        }
    }
    let Some(media) = payload
        .get_mut("media")
        .and_then(serde_json::Value::as_array_mut)
    else {
        return;
    };
    for item in media {
        let Some(id) = item.get("id").and_then(serde_json::Value::as_str) else {
            continue;
        };
        let Some(relative) = media_paths.get(id) else {
            continue;
        };
        item["source"] = serde_json::json!({
            "kind": "project_file",
            "uri": relative,
        });
    }
}

pub fn current_context_source_hash(document: &ProjectDocument) -> Result<String, PortableError> {
    let manual_notes = document.manual_notes();
    source_hash(document, document.authoring_bundle(), manual_notes)
}

// ---------------------------------------------------------------------------
// Agent context building
// ---------------------------------------------------------------------------

fn collect_clips_for_scene(
    tracks: &[crate::TimelineTrack],
    media_by_id: &HashMap<MediaId, &MediaItem>,
    source_by_media: &HashMap<MediaId, String>,
    start: RationalTime,
    end: RationalTime,
) -> Result<Vec<AgentContextClip>, PortableError> {
    let mut clips = Vec::new();
    for track in tracks {
        for clip in track.clips() {
            let clip_end = clip
                .timeline_start()
                .checked_add(clip.timeline_duration())
                .map_err(|_| PortableError::InvalidField)?;
            if clip_end <= start || clip.timeline_start() >= end {
                continue;
            }
            let (media_id, text, sequence_id) = match clip.content() {
                ClipContent::Media { media_id, .. } => (Some(*media_id), None, None),
                ClipContent::Text { text, .. } | ClipContent::Caption { text, .. } => (
                    None,
                    Some(excerpt(text, MAX_CONTEXT_TEXT_EXCERPT_CHARS)),
                    None,
                ),
                ClipContent::Compound { sequence_id } => (None, None, Some(*sequence_id)),
            };
            let (has_animation, has_curves, has_effects, has_shader, has_transition) =
                match clip.settings() {
                    ClipSettings::Visual(settings) => (
                        !settings.animation.is_empty(),
                        settings
                            .curves
                            .as_ref()
                            .is_some_and(|curves| !curves.is_identity()),
                        !settings.effects.is_empty(),
                        settings.shader.is_some(),
                        settings.transition_in.is_some() || settings.transition_out.is_some(),
                    ),
                    ClipSettings::Audio(_) => (false, false, false, false, false),
                };
            let offset = if clip.timeline_start() >= start {
                clip.timeline_start()
                    .checked_sub(start)
                    .unwrap_or(RationalTime::ZERO)
            } else {
                RationalTime::ZERO
            };
            let media = media_id.and_then(|id| media_by_id.get(&id).copied());
            clips.push(AgentContextClip {
                clip_id: clip.id(),
                track_id: track.id(),
                track_kind: track.kind(),
                kind: clip_kind_name(clip.content()).to_owned(),
                start: clip.timeline_start(),
                duration: clip.timeline_duration(),
                scene_offset: offset,
                media_id,
                media_name: media.map(media_label),
                source_id: media_id.and_then(|id| source_by_media.get(&id).cloned()),
                text,
                sequence_id,
                has_animation,
                has_curves,
                has_effects,
                has_shader,
                has_transition,
            });
        }
    }
    clips.sort_by(|left, right| {
        left.start
            .cmp(&right.start)
            .then_with(|| left.track_id.to_string().cmp(&right.track_id.to_string()))
            .then_with(|| left.clip_id.to_string().cmp(&right.clip_id.to_string()))
    });
    if clips.len() > MAX_CONTEXT_SCENE_CLIPS {
        clips.truncate(MAX_CONTEXT_SCENE_CLIPS);
    }
    Ok(clips)
}

fn build_scenes(
    document: &ProjectDocument,
    media_by_id: &HashMap<MediaId, &MediaItem>,
    source_by_media: &HashMap<MediaId, String>,
) -> Result<Vec<AgentContextScene>, PortableError> {
    let timeline = document.timeline();
    let tracks = timeline.tracks();
    let mut intervals: Vec<(RationalTime, RationalTime)> = Vec::new();
    for track in tracks {
        for clip in track.clips() {
            let end = clip
                .timeline_start()
                .checked_add(clip.timeline_duration())
                .map_err(|_| PortableError::InvalidField)?;
            if clip.timeline_duration().is_positive() {
                intervals.push((clip.timeline_start(), end));
            }
        }
    }
    if intervals.is_empty() {
        return Ok(Vec::new());
    }
    intervals.sort();
    let mut merged: Vec<(RationalTime, RationalTime)> = Vec::new();
    for (start, end) in intervals {
        if let Some((_, previous_end)) = merged.last_mut()
            && start <= *previous_end
        {
            if end > *previous_end {
                *previous_end = end;
            }
            continue;
        }
        merged.push((start, end));
    }

    let markers: Vec<(RationalTime, String)> = timeline
        .markers()
        .iter()
        .map(|marker| (marker.timeline_time(), marker.label().to_owned()))
        .collect();
    let marker_at = |time: RationalTime| -> Option<String> {
        markers
            .iter()
            .find(|(at, _)| *at == time)
            .map(|(_, label)| label.clone())
    };
    let mut spans: Vec<(RationalTime, RationalTime, Option<String>)> = Vec::new();
    if markers.is_empty() {
        for (start, end) in merged {
            spans.push((start, end, None));
        }
    } else {
        let content_end = merged
            .last()
            .map(|(_, end)| *end)
            .unwrap_or(RationalTime::ZERO);
        let mut boundaries: Vec<RationalTime> = vec![RationalTime::ZERO];
        for (at, _) in &markers {
            if *at > RationalTime::ZERO && *at < content_end && !boundaries.contains(at) {
                boundaries.push(*at);
            }
        }
        if content_end > RationalTime::ZERO {
            boundaries.push(content_end);
        }
        boundaries.sort();
        boundaries.dedup();
        for pair in boundaries.windows(2) {
            let (start, end) = (pair[0], pair[1]);
            if !merged
                .iter()
                .any(|(clip_start, clip_end)| *clip_start < end && *clip_end > start)
            {
                continue;
            }
            spans.push((start, end, marker_at(start)));
        }
    }

    let mut scenes = Vec::new();
    for (index, (start, end, marker_title)) in spans.into_iter().enumerate() {
        if scenes.len() >= MAX_CONTEXT_SCENES {
            break;
        }
        let duration = end
            .checked_sub(start)
            .map_err(|_| PortableError::InvalidField)?;
        let title = marker_title
            .filter(|title| !title.trim().is_empty())
            .unwrap_or_else(|| format!("Scene {}", index + 1));
        let clips = collect_clips_for_scene(tracks, media_by_id, source_by_media, start, end)?;
        scenes.push(AgentContextScene {
            index: index as u32 + 1,
            title,
            start,
            duration,
            clips,
        });
    }
    Ok(scenes)
}

fn build_context_data(
    document: &ProjectDocument,
    bundle: Option<&AuthoringBundle>,
) -> Result<AgentContextData, PortableError> {
    let mut media_by_id: HashMap<MediaId, &MediaItem> = HashMap::new();
    for item in document.media_items() {
        media_by_id.insert(item.id(), item);
    }
    let mut source_by_media: HashMap<MediaId, String> = HashMap::new();
    let mut source_views: Vec<AgentContextSource> = Vec::new();
    if let Some(bundle) = bundle {
        let clips = clips_by_media(document);
        let entries: HashMap<&str, &BundleSourceEntry> = bundle
            .manifest
            .sources
            .iter()
            .map(|entry| (entry.id.as_str(), entry))
            .collect();
        let mut grouped: BTreeMap<String, AgentContextSource> = BTreeMap::new();
        for relation in &bundle.manifest.relationships {
            let Some(entry) = entries.get(relation.source_id.as_str()) else {
                continue;
            };
            if let Some(media_id) = relation.media_id
                && relation.role != BundleRelationRole::Dependency
            {
                source_by_media
                    .entry(media_id)
                    .or_insert_with(|| entry.id.clone());
            }
            let row = grouped
                .entry(entry.id.clone())
                .or_insert_with(|| AgentContextSource {
                    source_id: entry.id.clone(),
                    kind: entry.kind,
                    path: entry.path.clone(),
                    digest: entry.digest.clone(),
                    size_bytes: entry.size_bytes,
                    media_ids: Vec::new(),
                    clip_ids: Vec::new(),
                    role: relation.role,
                });
            if let Some(media_id) = relation.media_id
                && !row.media_ids.contains(&media_id)
            {
                row.media_ids.push(media_id);
            }
            if relation.media_id.is_none() {
                for clip_id in &relation.clip_ids {
                    if !row.clip_ids.contains(clip_id) {
                        row.clip_ids.push(*clip_id);
                    }
                }
            }
        }
        for entry in &bundle.manifest.sources {
            grouped
                .entry(entry.id.clone())
                .or_insert_with(|| AgentContextSource {
                    source_id: entry.id.clone(),
                    kind: entry.kind,
                    path: entry.path.clone(),
                    digest: entry.digest.clone(),
                    size_bytes: entry.size_bytes,
                    media_ids: Vec::new(),
                    clip_ids: Vec::new(),
                    role: BundleRelationRole::GeneratedSource,
                });
        }
        for row in grouped.values_mut() {
            row.media_ids.sort_by_key(ToString::to_string);
            row.media_ids.dedup();
            let mut clip_ids: Vec<ClipId> = row
                .media_ids
                .iter()
                .filter_map(|id| clips.get(id))
                .flatten()
                .copied()
                .collect();
            if clip_ids.is_empty() {
                clip_ids = row.clip_ids.clone();
            }
            row.clip_ids = clip_ids;
            row.clip_ids.sort_by_key(ToString::to_string);
            row.clip_ids.dedup();
            if row.clip_ids.len() > 2_048 {
                row.clip_ids.truncate(2_048);
            }
        }
        source_views = grouped.into_values().collect();
        source_views.sort_by(|left, right| left.source_id.cmp(&right.source_id));
    }

    let canvas = document.timeline().sequence_canvas();
    let frame_rate = document.timeline().sequence_frame_rate();
    let duration = document.timeline().content_end().ok().flatten();
    let ai_generation = document.effective_ai_generation_settings();
    let mut markers: Vec<String> = document
        .timeline()
        .markers()
        .iter()
        .map(|marker| {
            format!(
                "{} @ {}",
                marker.label(),
                format_time_brief(marker.timeline_time())
            )
        })
        .collect();
    markers.truncate(64);

    let mut visible_text: Vec<String> = Vec::new();
    for track in document.timeline().tracks() {
        for clip in track.clips() {
            match clip.content() {
                ClipContent::Text { text, .. } | ClipContent::Caption { text, .. } => {
                    let text = excerpt(text, MAX_CONTEXT_TEXT_EXCERPT_CHARS);
                    if !text.is_empty() && !visible_text.contains(&text) {
                        visible_text.push(text);
                    }
                }
                _ => {}
            }
            if visible_text.len() >= MAX_CONTEXT_VISIBLE_TEXT_ITEMS {
                break;
            }
        }
        if visible_text.len() >= MAX_CONTEXT_VISIBLE_TEXT_ITEMS {
            break;
        }
    }

    let scenes = build_scenes(document, &media_by_id, &source_by_media)?;

    let mut important_clips = Vec::new();
    let mut shader_names = Vec::new();
    for shader in document.shaders() {
        shader_names.push(AgentContextShader {
            shader_id: shader.id(),
            name: shader.name().to_owned(),
            source_id: source_views
                .iter()
                .find(|source| source.source_id == format!("shader:{}", shader.id()))
                .map(|source| source.source_id.clone()),
            digest: source_views
                .iter()
                .find(|source| source.source_id == format!("shader:{}", shader.id()))
                .map(|source| source.digest.clone()),
        });
    }
    for track in document.timeline().tracks() {
        for clip in track.clips() {
            let ClipSettings::Visual(settings) = clip.settings() else {
                continue;
            };
            let mut reasons = Vec::new();
            if !settings.animation.is_empty() {
                reasons.push("keyframes".to_owned());
            }
            if settings
                .curves
                .as_ref()
                .is_some_and(|curves| !curves.is_identity())
            {
                reasons.push("tone curves".to_owned());
            }
            if !settings.effects.is_empty() {
                reasons.push("effects".to_owned());
            }
            if settings.shader.is_some() {
                reasons.push("shader".to_owned());
            }
            if settings.transition_in.is_some() {
                reasons.push("transition in".to_owned());
            }
            if settings.transition_out.is_some() {
                reasons.push("transition out".to_owned());
            }
            if !reasons.is_empty() {
                important_clips.push(AgentContextClipImportance {
                    clip_id: clip.id(),
                    track_id: track.id(),
                    reasons,
                });
            }
        }
    }

    let ai_state = document.ai_generation_state();
    let mut open_items: Vec<String> = Vec::new();
    let mut push_open = |text: String| {
        if open_items.len() < MAX_CONTEXT_OPEN_ITEMS && !open_items.contains(&text) {
            open_items.push(excerpt(&text, 900));
        }
    };
    for asset in &ai_state.generated_assets {
        if !asset.compatible {
            push_open(format!(
                "Generated asset {} differs from the project's AI selection ({}); regenerate it deliberately.",
                asset.media_id,
                asset.differences.join(", ")
            ));
        }
    }
    if let Some(warning) = &ai_state.export_warning {
        push_open(warning.clone());
    }
    let media_clips = clips_by_media(document);
    let mut render_only_media = Vec::new();
    for item in document.media_items() {
        let Some(generation) = item.generation() else {
            continue;
        };
        let has_source = source_by_media.contains_key(&item.id())
            || source_views
                .iter()
                .any(|source| source.media_ids.contains(&item.id()));
        if !has_source {
            let mut clip_ids = media_clips.get(&item.id()).cloned().unwrap_or_default();
            clip_ids.sort_by_key(ToString::to_string);
            clip_ids.dedup();
            render_only_media.push(AgentContextRenderOnlyMedia {
                media_id: item.id(),
                name: excerpt(&media_label(item), 240),
                clip_ids,
                reason: format!(
                    "generated as {} but no source file is bundled",
                    generation.kind.wire_name()
                ),
            });
            push_open(format!(
                "Generated asset {} ({}) has only its render; its authoring source is not in the bundle.",
                item.id(),
                media_label(item)
            ));
        }
    }
    let missing_dependencies = bundle
        .map(|bundle| bundle.manifest.missing_dependencies.clone())
        .unwrap_or_default();
    for missing in &missing_dependencies {
        push_open(format!(
            "Missing {} dependency {} ({}).",
            missing.kind, missing.path, missing.reason
        ));
    }
    let mut external_media = bundle
        .map(|bundle| bundle.manifest.external_media.clone())
        .unwrap_or_default();
    external_media.sort_by_key(|left| left.media_id.to_string());

    let mut session_summaries = Vec::new();
    for session in document.assistant_sessions() {
        let recent_requests = session
            .entries
            .iter()
            .filter(|entry| entry.role == ProjectAssistantRole::User)
            .take(3)
            .map(|entry| excerpt(&entry.text, 160))
            .collect();
        session_summaries.push(AgentContextSessionSummary {
            session_id: session.id.clone(),
            title: session.title.clone(),
            entry_count: session.entries.len() as u32,
            updated_at: session.updated_at,
            open_items: session.open_items.clone(),
            recent_requests,
            related_media_ids: session.related_media_ids.clone(),
            related_source_ids: session.related_source_ids.clone(),
            related_clip_ids: session.related_clip_ids.clone(),
        });
        for item in &session.open_items {
            push_open(format!("Session {} open item: {}", session.title, item));
        }
    }

    let summary = format!(
        "{}: {} scene(s), {} media item(s), canvas {}, frame rate {}, duration {}",
        document.name(),
        scenes.len(),
        document.media_items().len(),
        canvas
            .map(|canvas| format!("{}x{}", canvas.width(), canvas.height()))
            .unwrap_or_else(|| "not set".to_owned()),
        frame_rate
            .map(format_rate)
            .unwrap_or_else(|| "not set".to_owned()),
        duration
            .map(format_time_brief)
            .unwrap_or_else(|| "not set".to_owned())
    );

    let data = AgentContextData {
        project_id: document.id(),
        name: document.name().to_owned(),
        revision: document.revision(),
        canvas,
        frame_rate,
        duration,
        ai_generation,
        summary,
        markers,
        visible_text,
        scenes,
        sources: source_views,
        important_clips,
        shaders: shader_names,
        session_summaries,
        render_only_media,
        missing_dependencies,
        external_media,
        open_items,
        bundle_content_hash: bundle.map(|bundle| bundle.manifest.content_hash.clone()),
    };
    if !data.is_valid() {
        return Err(PortableError::InvalidField);
    }
    Ok(data)
}

fn render_markdown(data: &AgentContextData, manual_notes: &str) -> String {
    let mut text = String::new();
    text.push_str(&format!("# Project Agent Context — {}\n\n", data.name));
    text.push_str(&format!(
        "Generated from `.orproj` revision {} (source hash in structured context). Do not paste secrets here; manual notes are preserved across regeneration.\n\n",
        data.revision.value()
    ));
    text.push_str("## Purpose, style and intent (authored notes — preserved)\n\n");
    if manual_notes.trim().is_empty() {
        text.push_str("No authored purpose/style notes are recorded in this project yet. Use `or project context note` to add them.\n\n");
    } else {
        text.push_str(manual_notes.trim());
        text.push_str("\n\n");
    }
    text.push_str("## Overview (derived from project data)\n\n");
    text.push_str(&format!("- {}\n", data.summary));
    if !data.markers.is_empty() {
        text.push_str(&format!(
            "- Timeline markers: {}\n",
            data.markers.join("; ")
        ));
    }
    text.push_str(&format!(
        "- AI video generation target: {}x{} at {} fps\n",
        data.ai_generation.width,
        data.ai_generation.height,
        format_rate(data.ai_generation.frame_rate)
    ));
    if !data.visible_text.is_empty() {
        text.push_str("- Visible text/caption excerpts:\n");
        for item in &data.visible_text {
            text.push_str(&format!(
                "  - {}\n",
                excerpt(item, MAX_CONTEXT_TEXT_EXCERPT_CHARS)
            ));
        }
    }
    if let Some(hash) = &data.bundle_content_hash {
        text.push_str(&format!("- Bundle content hash: `{hash}`\n"));
    }
    text.push_str("\n## Timeline scenes (in order)\n\n");
    if data.scenes.is_empty() {
        text.push_str("No clips have been placed on the timeline yet.\n");
    } else {
        for scene in &data.scenes {
            text.push_str(&format!(
                "### {}. {} — {} to {} ({})\n\n",
                scene.index,
                scene.title,
                format_time_brief(scene.start),
                format_time_brief(
                    scene
                        .start
                        .checked_add(scene.duration)
                        .unwrap_or(scene.start)
                ),
                format_time(scene.duration)
            ));
            for clip in &scene.clips {
                let mut details = Vec::new();
                if let Some(media) = &clip.media_name {
                    details.push(format!("media: {media}"));
                }
                if let Some(source_id) = &clip.source_id {
                    details.push(format!("source: {source_id}"));
                }
                if let Some(text) = &clip.text {
                    details.push(format!("text: \"{text}\""));
                }
                if let Some(sequence_id) = &clip.sequence_id {
                    details.push(format!("sequence: {sequence_id}"));
                }
                let mut flags = Vec::new();
                if clip.has_animation {
                    flags.push("keyframes");
                }
                if clip.has_curves {
                    flags.push("curves");
                }
                if clip.has_effects {
                    flags.push("effects");
                }
                if clip.has_shader {
                    flags.push("shader");
                }
                if clip.has_transition {
                    flags.push("transition");
                }
                if !flags.is_empty() {
                    details.push(format!("keep: {}", flags.join(", ")));
                }
                text.push_str(&format!(
                    "- {} `{}` on {:?} track `{}`: at {}, lasts {}{}{}\n",
                    clip.kind,
                    clip.clip_id,
                    clip.track_kind,
                    clip.track_id,
                    format_time_brief(clip.start),
                    format_time_brief(clip.duration),
                    if details.is_empty() { "" } else { " — " },
                    details.join("; ")
                ));
            }
            text.push('\n');
        }
    }
    text.push_str("## Generated assets and source map\n\n");
    if data.sources.is_empty() {
        text.push_str("No authoring sources are bundled yet.\n");
    } else {
        for source in &data.sources {
            text.push_str(&format!(
                "- `{}` [{}] `{}` ({} bytes, sha256 `{}`)",
                source.source_id,
                source.kind.wire_name(),
                source.path,
                source.size_bytes,
                source.digest
            ));
            if !source.media_ids.is_empty() {
                let media: Vec<String> = source.media_ids.iter().map(ToString::to_string).collect();
                text.push_str(&format!("; media: {}", media.join(", ")));
            }
            if !source.clip_ids.is_empty() {
                let clips: Vec<String> = source.clip_ids.iter().map(ToString::to_string).collect();
                text.push_str(&format!("; clips: {}", clips.join(", ")));
            }
            text.push('\n');
        }
    }
    if !data.render_only_media.is_empty() {
        text.push_str("\nGenerated media with no bundled source (render only):\n");
        for media in &data.render_only_media {
            text.push_str(&format!(
                "- {} `{}`: {}\n",
                media.media_id, media.name, media.reason
            ));
        }
    }
    text.push_str("\n## Sources, shaders and animation definitions to keep\n\n");
    if !data.shaders.is_empty() {
        for shader in &data.shaders {
            text.push_str(&format!(
                "- shader `{}` ({}){}\n",
                shader.name,
                shader.shader_id,
                shader
                    .source_id
                    .as_deref()
                    .map(|id| format!(" — source {id}"))
                    .unwrap_or_default()
            ));
        }
    }
    if !data.important_clips.is_empty() {
        for clip in &data.important_clips {
            text.push_str(&format!(
                "- keep clip `{}` on track `{}`: {}\n",
                clip.clip_id,
                clip.track_id,
                clip.reasons.join(", ")
            ));
        }
    }
    if data.shaders.is_empty() && data.important_clips.is_empty() {
        text.push_str("No shaders, keyframes, curves, transitions or effects are recorded.\n");
    }
    text.push_str("\n## Assistant sessions\n\n");
    if data.session_summaries.is_empty() {
        text.push_str("No project Assistant sessions are packaged yet. Import one with `or project session import`.\n");
    } else {
        for session in &data.session_summaries {
            text.push_str(&format!(
                "- {} (`{}`, {} entries)\n",
                session.title, session.session_id, session.entry_count
            ));
            if !session.recent_requests.is_empty() {
                text.push_str(&format!(
                    "  - recent requests: {}\n",
                    session.recent_requests.join(" | ")
                ));
            }
            for item in &session.open_items {
                text.push_str(&format!("  - open: {item}\n"));
            }
        }
    }
    text.push_str("\n## Open items and portability notes\n\n");
    if data.open_items.is_empty()
        && data.missing_dependencies.is_empty()
        && data.external_media.is_empty()
    {
        text.push_str("No open issues are recorded.\n");
    } else {
        for item in &data.open_items {
            text.push_str(&format!("- {item}\n"));
        }
        for missing in &data.missing_dependencies {
            text.push_str(&format!(
                "- Missing dependency: {} `{}` ({})\n",
                missing.kind, missing.path, missing.reason
            ));
        }
        if !data.external_media.is_empty() {
            text.push_str(&format!(
                "- {} media item(s) are external/unbundled renders; verify them on this machine before claiming the project is fully portable.\n",
                data.external_media.len()
            ));
            for media in &data.external_media {
                text.push_str(&format!(
                    "  - {} `{}` ({}, bundled: {})\n",
                    media.media_id, media.name, media.role, media.bundled
                ));
            }
        }
    }
    if text.len() > MAX_AGENT_CONTEXT_MARKDOWN_BYTES {
        let mut cut = MAX_AGENT_CONTEXT_MARKDOWN_BYTES.saturating_sub(120);
        while cut > 0 && !text.is_char_boundary(cut) {
            cut -= 1;
        }
        text.truncate(cut);
        text.push_str(
            "\n\n[Context summary truncated at the byte bound; use the structured context data or the project queries for the complete bounded outline.]\n",
        );
    }
    text
}

pub fn build_context(
    document: &ProjectDocument,
    bundle: Option<&AuthoringBundle>,
    manual_notes: Option<&str>,
) -> Result<ProjectAgentContext, PortableError> {
    let manual_notes = manual_notes
        .or_else(|| {
            document
                .agent_context()
                .map(|context| context.manual_notes.as_str())
        })
        .unwrap_or("")
        .to_owned();
    if manual_notes.len() > MAX_AGENT_NOTES_BYTES {
        return Err(PortableError::InvalidField);
    }
    let data = build_context_data(document, bundle)?;
    let markdown = render_markdown(&data, &manual_notes);
    if markdown.len() > MAX_AGENT_CONTEXT_MARKDOWN_BYTES {
        return Err(PortableError::InvalidField);
    }
    let source_hash = source_hash(document, bundle, &manual_notes)?;
    let context = ProjectAgentContext {
        format: PROJECT_AGENT_CONTEXT_FORMAT.to_owned(),
        schema_version: CURRENT_AGENT_CONTEXT_SCHEMA_VERSION,
        generated_revision: document.revision(),
        source_hash,
        manual_notes,
        data,
        markdown,
    };
    context.validate()?;
    Ok(context)
}

// ---------------------------------------------------------------------------
// Sync and verification entry points
// ---------------------------------------------------------------------------

/// Rebuilds the embedded bundle from the project's current references and
/// refreshes the derived agent context. Existing bundled sources are preserved
/// when a project has moved and its original external paths are unreachable.
/// Materialise bundled 3D model files and their dependencies into the project
/// folder when they are missing, so a project copied to another machine can
/// still load its authored Scene3D media before any source extraction. Existing
/// local files are never overwritten.
pub(crate) fn restore_portable_models(document: &ProjectDocument, project_path: &Path) -> usize {
    let Some(bundle) = document.authoring_bundle() else {
        return 0;
    };
    let project_dir = project_path.parent().unwrap_or_else(|| Path::new("."));
    let write_missing = |relative: &str, bytes: &[u8]| -> bool {
        let Some(clean) = sanitize_relative_ref(relative) else {
            return false;
        };
        let target = project_dir.join(clean);
        if target.is_file() {
            return false;
        }
        if let Some(parent) = target.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        std::fs::write(target, bytes).is_ok()
    };
    let mut model_paths: Vec<String> = Vec::new();
    for source in &bundle.manifest.sources {
        if source.kind != BundleSourceKind::Model {
            continue;
        }
        let Some(relative) = source.path.strip_prefix("sources/models/") else {
            continue;
        };
        if let Some(clean) = sanitize_relative_ref(relative) {
            if let Ok(bytes) = bundle.source_bytes(source) {
                let _ = write_missing(&clean, &bytes);
            }
            model_paths.push(clean);
        }
    }
    model_paths.sort_by_key(|path| std::cmp::Reverse(path.len()));
    let mut restored = 0usize;
    for source in &bundle.manifest.sources {
        if source.kind == BundleSourceKind::Media {
            let Some(relative) = source.path.strip_prefix("sources/") else {
                continue;
            };
            if let Some(clean) = sanitize_relative_ref(relative)
                && clean.starts_with("media/")
                && let Ok(bytes) = bundle.source_bytes(source)
                && write_missing(&clean, &bytes)
            {
                restored += 1;
            }
            continue;
        }
        if source.kind != BundleSourceKind::Dependency {
            continue;
        }
        let destination = if let Some(rest) = source.path.strip_prefix("sources/models/") {
            model_paths.iter().find_map(|model| {
                rest.strip_prefix(&format!("{model}/"))
                    .and_then(sanitize_relative_ref)
            })
        } else if let Some(rest) = source.path.strip_prefix("sources/textures/") {
            sanitize_relative_ref(rest)
        } else {
            None
        };
        let Some(destination) = destination else {
            continue;
        };
        if let Ok(bytes) = bundle.source_bytes(source)
            && write_missing(&destination, &bytes)
        {
            restored += 1;
        }
    }
    restored
}

pub fn sync_portable_data(
    document: &mut ProjectDocument,
    project_path: &Path,
) -> Result<PortableSyncReport, PortableError> {
    let project_dir = project_path.parent().unwrap_or_else(|| Path::new("."));
    let old_bundle = document.authoring_bundle().cloned();
    let old_context = document.agent_context().cloned();
    let (bundle, _clips) = collect_bundle(document, project_dir)?;
    let new_context = build_context(document, Some(&bundle), None)?;
    let mut report = PortableSyncReport {
        source_count: bundle.manifest.sources.len() as u32,
        blob_count: bundle.blobs.len() as u32,
        total_source_bytes: bundle.manifest.sources.iter().map(|s| s.size_bytes).sum(),
        missing_dependency_count: bundle.manifest.missing_dependencies.len() as u32,
        external_media_count: bundle.manifest.external_media.len() as u32,
        render_only_count: new_context.data.render_only_media.len() as u32,
        ..PortableSyncReport::default()
    };
    if let Some(old) = &old_bundle {
        let old_ids: BTreeSet<&str> = old.manifest.sources.iter().map(|s| s.id.as_str()).collect();
        let new_ids: BTreeSet<&str> = bundle
            .manifest
            .sources
            .iter()
            .map(|s| s.id.as_str())
            .collect();
        report.sources_removed = old_ids.difference(&new_ids).count() as u32;
        report.sources_added = new_ids.difference(&old_ids).count() as u32;
        for entry in &bundle.manifest.sources {
            if let Some(previous) = old
                .manifest
                .sources
                .iter()
                .find(|candidate| candidate.id == entry.id)
                && previous.digest != entry.digest
            {
                report.sources_updated += 1;
            }
        }
    } else {
        report.sources_added = report.source_count;
    }
    report.bundle_changed = old_bundle.as_ref() != Some(&bundle);
    report.context_changed = old_context.as_ref() != Some(&new_context)
        || old_context
            .as_ref()
            .is_some_and(|old| old.generated_revision != document.revision());
    document.apply_portable_state(Some(bundle), Some(new_context));
    Ok(report)
}

/// Rebuilds only the in-memory agent context after a command. It never scans
/// the filesystem, so ordinary editing stays cheap and deterministic.
pub fn refresh_context_data(document: &mut ProjectDocument) -> Result<bool, PortableError> {
    let before = document.agent_context().cloned();
    let manual_notes = before
        .as_ref()
        .map(|context| context.manual_notes.as_str())
        .unwrap_or("");
    let mut bundle = document.authoring_bundle().cloned();
    if let Some(current) = bundle.as_mut() {
        let clips = clips_by_media(document);
        let mut changed = false;
        for relation in &mut current.manifest.relationships {
            let next = relation
                .media_id
                .and_then(|media_id| clips.get(&media_id))
                .cloned()
                .unwrap_or_default();
            let mut next = next;
            next.sort_by_key(ToString::to_string);
            next.dedup();
            if relation.clip_ids != next {
                relation.clip_ids = next;
                changed = true;
            }
        }
        if changed {
            current.manifest.content_hash = bundle_content_hash(&current.manifest)?;
        }
    }
    let context = build_context(document, bundle.as_ref(), Some(manual_notes))?;
    let changed =
        before.as_ref() != Some(&context) || document.authoring_bundle() != bundle.as_ref();
    document.apply_portable_state(bundle, Some(context));
    Ok(changed)
}

pub fn build_bundle_summary(document: &ProjectDocument) -> AuthoringBundleSummary {
    document
        .authoring_bundle()
        .map(AuthoringBundleSummary::from_bundle)
        .unwrap_or_else(|| AuthoringBundleSummary::from_bundle(&AuthoringBundle::empty()))
}

pub fn read_authoring_source(
    document: &ProjectDocument,
    source_id: Option<&str>,
    path: Option<&str>,
) -> Result<AuthoringSourceContent, PortableError> {
    let bundle = document
        .authoring_bundle()
        .ok_or_else(|| PortableError::MissingBlob("no authoring bundle".to_owned()))?;
    let entry = bundle
        .manifest
        .sources
        .iter()
        .find(|entry| {
            source_id.is_some_and(|id| entry.id == id)
                || path.is_some_and(|path| entry.path == path)
        })
        .ok_or_else(|| PortableError::MissingBlob("source not found".to_owned()))?
        .clone();
    let bytes = bundle.source_bytes(&entry)?;
    let utf8_text = String::from_utf8(bytes.clone()).ok();
    let mut media_ids: Vec<MediaId> = bundle
        .manifest
        .relationships
        .iter()
        .filter(|relation| relation.source_id == entry.id)
        .filter_map(|relation| relation.media_id)
        .collect();
    media_ids.sort_by_key(ToString::to_string);
    media_ids.dedup();
    let mut clip_ids: Vec<ClipId> = bundle
        .manifest
        .relationships
        .iter()
        .filter(|relation| relation.source_id == entry.id)
        .flat_map(|relation| relation.clip_ids.iter().copied())
        .collect();
    clip_ids.sort_by_key(ToString::to_string);
    clip_ids.dedup();
    Ok(AuthoringSourceContent {
        source: entry,
        content_base64: BASE64.encode(bytes),
        utf8_text,
        media_ids,
        clip_ids,
    })
}

/// Replaces the bytes of one bundled source. Returns the new digest; callers
/// refresh the context and, when the source is a scene3d document, apply the
/// scene change through the normal project command path.
pub fn write_authoring_source(
    document: &mut ProjectDocument,
    source_id: Option<&str>,
    path: Option<&str>,
    bytes: Vec<u8>,
) -> Result<(BundleSourceEntry, Option<MediaId>), PortableError> {
    if bytes.len() > MAX_BUNDLE_SOURCE_BYTES {
        return Err(PortableError::SourceTooLarge);
    }
    let mut bundle = document
        .authoring_bundle()
        .cloned()
        .ok_or_else(|| PortableError::MissingBlob("no authoring bundle".to_owned()))?;
    let index = bundle
        .manifest
        .sources
        .iter()
        .position(|entry| {
            source_id.is_some_and(|id| entry.id == id)
                || path.is_some_and(|path| entry.path == path)
        })
        .ok_or_else(|| PortableError::MissingBlob("source not found".to_owned()))?;
    let source_id = bundle.manifest.sources[index].id.clone();
    let kind = bundle.manifest.sources[index].kind;
    let digest = sha256_hex(&bytes);
    if kind == BundleSourceKind::Scene3d {
        let text = std::str::from_utf8(&bytes).map_err(|_| PortableError::InvalidField)?;
        Scene3dDocument::parse(text).map_err(|_| PortableError::InvalidField)?;
    }
    bundle.blobs.insert(digest.clone(), compress_bytes(&bytes)?);
    bundle.manifest.sources[index].digest = digest;
    bundle.manifest.sources[index].size_bytes = bytes.len() as u64;
    let referenced: BTreeSet<&str> = bundle
        .manifest
        .sources
        .iter()
        .map(|source| source.digest.as_str())
        .collect();
    bundle
        .blobs
        .retain(|key, _| referenced.contains(key.as_str()));
    let entry = bundle.manifest.sources[index].clone();
    bundle.manifest.content_hash = bundle_content_hash_after_source_change(&bundle.manifest)?;
    bundle.validate()?;
    let media_id = bundle
        .manifest
        .relationships
        .iter()
        .find(|relation| relation.source_id == source_id)
        .and_then(|relation| relation.media_id);
    let manual_notes = document.manual_notes().to_owned();
    document.apply_portable_state(Some(bundle), None);
    let bundle_ref = document.authoring_bundle().cloned();
    let context = build_context(document, bundle_ref.as_ref(), Some(&manual_notes))?;
    document.apply_portable_state(bundle_ref, Some(context));
    Ok((entry, media_id))
}

fn bundle_content_hash_after_source_change(
    manifest: &BundleManifest,
) -> Result<String, PortableError> {
    bundle_content_hash(manifest)
}

pub fn verify_bundle(
    document: &ProjectDocument,
    project_dir: Option<&Path>,
    external_availability: Option<&HashMap<MediaId, bool>>,
) -> BundleVerification {
    let mut issues = Vec::new();
    let mut integrity_ok = true;
    let mut source_count = 0u32;
    let mut blob_count = 0u32;
    let mut total_source_bytes = 0u64;
    let mut missing_dependencies = Vec::new();
    let mut external_media = Vec::new();
    let bundle = document.authoring_bundle();
    if let Some(bundle) = bundle {
        source_count = bundle.manifest.sources.len() as u32;
        blob_count = bundle.blobs.len() as u32;
        total_source_bytes = bundle
            .manifest
            .sources
            .iter()
            .map(|source| source.size_bytes)
            .sum();
        if let Err(error) = bundle.validate() {
            integrity_ok = false;
            issues.push(BundleIssue {
                code: error.code().to_owned(),
                message: error.to_string(),
                source_id: None,
                media_id: None,
            });
        }
        match bundle_content_hash(&bundle.manifest) {
            Ok(expected) if expected != bundle.manifest.content_hash => {
                integrity_ok = false;
                issues.push(BundleIssue {
                    code: "BUNDLE_CONTENT_HASH_MISMATCH".to_owned(),
                    message: "the bundle manifest content hash does not match its contents"
                        .to_owned(),
                    source_id: None,
                    media_id: None,
                });
            }
            Err(error) => {
                integrity_ok = false;
                issues.push(BundleIssue {
                    code: error.code().to_owned(),
                    message: error.to_string(),
                    source_id: None,
                    media_id: None,
                });
            }
            _ => {}
        }
        for source in &bundle.manifest.sources {
            match bundle.source_bytes(source) {
                Ok(_) => {}
                Err(error) => {
                    integrity_ok = false;
                    issues.push(BundleIssue {
                        code: error.code().to_owned(),
                        message: format!("source {}: {error}", source.path),
                        source_id: Some(source.id.clone()),
                        media_id: None,
                    });
                }
            }
        }
        missing_dependencies = bundle.manifest.missing_dependencies.clone();
        external_media = bundle.manifest.external_media.clone();
        for missing in &missing_dependencies {
            issues.push(BundleIssue {
                code: "BUNDLE_DEPENDENCY_MISSING".to_owned(),
                message: format!(
                    "missing {} `{}`: {}",
                    missing.kind, missing.path, missing.reason
                ),
                source_id: missing.source_id.clone(),
                media_id: missing.media_id,
            });
        }
        for media in &external_media {
            let mut message = format!("media `{}` is not bundled ({})", media.name, media.role);
            if let Some(relative) = &media.project_relative {
                message.push_str(&format!("; project-relative `{relative}`"));
            }
            let mut missing_on_host = false;
            if let Some(project_dir) = project_dir
                && let Some(relative) = media.project_relative.as_deref()
                && !project_dir.join(relative).exists()
            {
                missing_on_host = true;
            }
            if let Some(values) = external_availability
                && values.get(&media.media_id) == Some(&false)
            {
                missing_on_host = true;
            }
            if missing_on_host {
                issues.push(BundleIssue {
                    code: "EXTERNAL_MEDIA_MISSING".to_owned(),
                    message: format!("{message}; the file is not available on this machine"),
                    source_id: media.source_id.clone(),
                    media_id: Some(media.media_id),
                });
            } else {
                issues.push(BundleIssue {
                    code: "EXTERNAL_MEDIA_UNBUNDLED".to_owned(),
                    message,
                    source_id: media.source_id.clone(),
                    media_id: Some(media.media_id),
                });
            }
        }
    } else {
        issues.push(BundleIssue {
            code: "BUNDLE_ABSENT".to_owned(),
            message: "the project has no authoring bundle yet; save or sync it".to_owned(),
            source_id: None,
            media_id: None,
        });
    }

    let recorded_context_hash = document
        .agent_context()
        .map(|context| context.source_hash.clone());
    let current_context_hash = current_context_source_hash(document).ok();
    let context_in_sync = match (&recorded_context_hash, &current_context_hash) {
        (Some(recorded), Some(current)) => recorded == current,
        _ => false,
    };
    if !context_in_sync {
        issues.push(BundleIssue {
            code: "AGENT_CONTEXT_STALE".to_owned(),
            message: "the generated Agent Context is missing or does not match the current project sources".to_owned(),
            source_id: None,
            media_id: None,
        });
    }
    let sessions = document.assistant_sessions();
    if let Err(error) = ProjectSessionArchive::encode(sessions) {
        integrity_ok = false;
        issues.push(BundleIssue {
            code: error.code().to_owned(),
            message: error.to_string(),
            source_id: None,
            media_id: None,
        });
    }

    let mut render_only_media: Vec<AgentContextRenderOnlyMedia> = document
        .agent_context()
        .map(|context| context.data.render_only_media.clone())
        .unwrap_or_default();
    if bundle.is_some()
        && let Ok(context) = build_context_data(document, bundle)
    {
        render_only_media = context.render_only_media;
    }
    let portable_complete = integrity_ok
        && missing_dependencies.is_empty()
        && external_media.is_empty()
        && context_in_sync;
    BundleVerification {
        integrity_ok,
        portable_complete,
        context_in_sync,
        source_count,
        blob_count,
        total_source_bytes,
        missing_dependency_count: missing_dependencies.len() as u32,
        external_media_count: external_media.len() as u32,
        issues,
        missing_dependencies,
        external_media,
        render_only_media,
        current_context_hash,
        recorded_context_hash,
    }
}

// ProjectDocument methods implemented here so the private fields in
// `project_document.rs` remain owned by that module's codec.
impl ProjectDocument {
    pub fn agent_context(&self) -> Option<&ProjectAgentContext> {
        self.portable_agent_context()
    }

    pub fn authoring_bundle(&self) -> Option<&AuthoringBundle> {
        self.portable_authoring_bundle()
    }

    pub fn assistant_sessions(&self) -> &[ProjectAssistantSession] {
        self.portable_assistant_sessions()
    }

    pub(crate) fn apply_portable_state(
        &mut self,
        bundle: Option<AuthoringBundle>,
        context: Option<ProjectAgentContext>,
    ) {
        self.set_portable_state(bundle, context);
    }

    pub fn manual_notes(&self) -> &str {
        self.agent_context()
            .map(|context| context.manual_notes.as_str())
            .unwrap_or("")
    }
}

// Keep the exported source-kind helper usable by CLI validation.
pub fn source_kind_from_cli(value: &str) -> Option<BundleSourceKind> {
    BundleSourceKind::parse(value)
}

pub fn session_role_from_cli(value: &str) -> Option<ProjectAssistantRole> {
    ProjectAssistantRole::parse(value)
}
