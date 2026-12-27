use crate::{RationalRate, RationalTime, UuidV4ParseError};
use serde::{
    Deserialize, Deserializer, Serialize,
    de::{SeqAccess, Visitor},
};
use std::{
    fmt,
    num::NonZeroU32,
    path::{Path, PathBuf},
    str::FromStr,
};
use url::Url;
use uuid::{Uuid, Version};

const MAX_DECIMAL_FRACTION_DIGITS: usize = 9;
pub const MAX_MEDIA_SOURCE_URI_BYTES: usize = 8192;
pub const MAX_PROJECT_MEDIA_PATH_BYTES: usize = 1024;
pub const MAX_MEDIA_CREDIT_TEXT_BYTES: usize = 1024;
pub const MAX_MEDIA_FORMAT_NAMES: usize = 32;
pub const MAX_MEDIA_FORMAT_NAME_BYTES: usize = 256;
pub const MAX_MEDIA_STREAMS: usize = 4096;
pub const MAX_MEDIA_CODEC_NAME_BYTES: usize = 256;
pub const MAX_MEDIA_CODEC_TYPE_BYTES: usize = 128;
pub const MAX_MEDIA_PIXEL_FORMAT_BYTES: usize = 128;
pub const MAX_MEDIA_CHANNEL_LAYOUT_BYTES: usize = 256;
/// Longest catalogue asset id a media item may record.
///
/// The catalogue's own ids are short (`or-sfx-whoosh`); the bound exists so a
/// hand-edited project cannot store a paragraph where an id belongs.
pub const MAX_MEDIA_ASSET_ID_BYTES: usize = 64;

/// Opaque persistent UUIDv4 identity for an imported project media item.
///
/// Probing a file does not create or assign a `MediaId`.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize)]
#[serde(transparent)]
pub struct MediaId(Uuid);

impl MediaId {
    /// Generates a new UUID version 4 media identity.
    pub fn generate() -> Self {
        Self(Uuid::new_v4())
    }
}

impl fmt::Display for MediaId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0, formatter)
    }
}

impl FromStr for MediaId {
    type Err = UuidV4ParseError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let uuid = Uuid::parse_str(value).map_err(UuidV4ParseError::InvalidUuid)?;
        validate_v4(uuid).map(Self)
    }
}

impl<'de> Deserialize<'de> for MediaId {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let uuid = Uuid::deserialize(deserializer)?;
        validate_v4(uuid)
            .map(Self)
            .map_err(serde::de::Error::custom)
    }
}

/// A validated `file:` URI for a local project media source.
#[derive(Clone, Debug, Eq, Hash, PartialEq, Serialize)]
#[serde(transparent)]
pub struct MediaSourceUri(String);

impl MediaSourceUri {
    pub fn parse(uri: impl AsRef<str>) -> Result<Self, MediaSourceUriError> {
        let uri = uri.as_ref();
        if uri.len() > MAX_MEDIA_SOURCE_URI_BYTES {
            return Err(MediaSourceUriError::TooLong);
        }
        let parsed = Url::parse(uri).map_err(|_| MediaSourceUriError::Invalid)?;
        if uri != parsed.as_str()
            || !has_valid_percent_escapes(uri)
            || parsed.scheme() != "file"
            || parsed.cannot_be_a_base()
            || !parsed.username().is_empty()
            || parsed.password().is_some()
            || parsed.port().is_some()
            || parsed.query().is_some()
            || parsed.fragment().is_some()
            || parsed
                .host_str()
                .is_some_and(|host| !host.is_empty() && !host.eq_ignore_ascii_case("localhost"))
            // A project file travels: a source recorded on another platform is
            // still a valid file URI and must keep this document openable.
            // Whether the path resolves on *this* host is decided when the
            // media is used, where an unreachable source becomes a missing
            // source the user can relink, not a load failure.
            || !parsed.path().starts_with('/')
            || parsed.path().len() == 1
        {
            return Err(MediaSourceUriError::Invalid);
        }
        let normalized = parsed.as_str().to_owned();
        if normalized.len() > MAX_MEDIA_SOURCE_URI_BYTES {
            return Err(MediaSourceUriError::TooLong);
        }
        Ok(Self(normalized))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Converts this validated local file URI back to a native path without
    /// passing through UTF-8 path conversion.
    pub fn to_file_path(&self) -> Result<std::path::PathBuf, MediaSourceUriError> {
        Url::parse(&self.0)
            .map_err(|_| MediaSourceUriError::Invalid)?
            .to_file_path()
            .map_err(|_| MediaSourceUriError::Invalid)
    }

    pub(crate) fn from_file_path(path: &Path) -> Result<Self, MediaSourceUriError> {
        let uri = Url::from_file_path(path).map_err(|_| MediaSourceUriError::Invalid)?;
        Self::parse(uri.as_str())
    }
}

/// A validated Android Storage Access Framework document URI.
#[derive(Clone, Debug, Eq, Hash, PartialEq, Serialize)]
#[serde(transparent)]
pub struct AndroidSafDocumentUri(String);

impl AndroidSafDocumentUri {
    pub fn parse(uri: impl AsRef<str>) -> Result<Self, MediaSourceUriError> {
        let uri = uri.as_ref();
        if uri.len() > MAX_MEDIA_SOURCE_URI_BYTES {
            return Err(MediaSourceUriError::TooLong);
        }
        let parsed = Url::parse(uri).map_err(|_| MediaSourceUriError::InvalidSafDocumentUri)?;
        let has_document_id = parsed.path_segments().is_some_and(|segments| {
            segments
                .collect::<Vec<_>>()
                .windows(2)
                .any(|parts| parts[0] == "document" && !parts[1].is_empty())
        });
        if uri != parsed.as_str()
            || !has_valid_percent_escapes(uri)
            || parsed.scheme() != "content"
            || parsed.cannot_be_a_base()
            || parsed.host_str().is_none_or(str::is_empty)
            || parsed.username() != ""
            || parsed.password().is_some()
            || parsed.port().is_some()
            || !has_document_id
            || parsed.query().is_some()
            || parsed.fragment().is_some()
        {
            return Err(MediaSourceUriError::InvalidSafDocumentUri);
        }
        Ok(Self(uri.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl<'de> Deserialize<'de> for AndroidSafDocumentUri {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let uri = String::deserialize(deserializer)?;
        Self::parse(uri).map_err(serde::de::Error::custom)
    }
}

fn has_valid_percent_escapes(value: &str) -> bool {
    let bytes = value.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            if index + 2 >= bytes.len()
                || !bytes[index + 1].is_ascii_hexdigit()
                || !bytes[index + 2].is_ascii_hexdigit()
            {
                return false;
            }
            index += 3;
        } else {
            index += 1;
        }
    }
    true
}

impl<'de> Deserialize<'de> for MediaSourceUri {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let uri = String::deserialize(deserializer)?;
        Self::parse(uri).map_err(serde::de::Error::custom)
    }
}

/// A media source reference persisted in a project.
#[derive(Clone, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum MediaSourceRef {
    #[serde(rename = "local_file")]
    FileUri {
        uri: MediaSourceUri,
    },
    AndroidSafDocumentUri {
        uri: AndroidSafDocumentUri,
    },
    /// A media file copied into the project directory, named by a safe
    /// project-relative path (`media/<file>`). Unlike `FileUri`, this reference
    /// survives moving the `.orproj` to another folder or machine.
    #[serde(rename = "project_file")]
    ProjectFile {
        uri: String,
    },
    /// A live 3D scene document saved in the project (no external media file).
    Scene3d {
        scene: String,
    },
}

/// Whether `path` is a safe project-relative media path.
///
/// Only files under the project's own `media/` folder qualify: the path must be
/// relative, use `/`, carry no empty, `.` or `..` segment, no control character
/// and no characters Windows refuses in a file name.
pub fn is_valid_project_media_path(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= MAX_PROJECT_MEDIA_PATH_BYTES
        && path.starts_with("media/")
        && !path.starts_with('/')
        && !path.contains('\\')
        && !path.chars().any(char::is_control)
        && path.split('/').all(|segment| {
            !segment.is_empty()
                && !segment.starts_with('.')
                && segment.trim() == segment
                && or_platform::portable_file_name_is_safe(segment)
        })
}

impl MediaSourceRef {
    pub fn local_file(uri: impl AsRef<str>) -> Result<Self, MediaSourceUriError> {
        MediaSourceUri::parse(uri).map(|uri| Self::FileUri { uri })
    }

    /// Builds a project-owned media reference from a safe project-relative path.
    pub fn project_file(path: impl AsRef<str>) -> Result<Self, MediaSourceUriError> {
        let path = path.as_ref();
        if !is_valid_project_media_path(path) {
            return Err(MediaSourceUriError::Invalid);
        }
        Ok(Self::ProjectFile {
            uri: path.to_owned(),
        })
    }

    /// Builds a local media reference from a native absolute path.
    ///
    /// The path is converted to a validated `file:` URI without a lossy
    /// string conversion. The path must be absolute; it is not canonicalized
    /// or checked for existence here.
    pub fn from_file_path(path: impl AsRef<Path>) -> Result<Self, MediaSourceUriError> {
        MediaSourceUri::from_file_path(path.as_ref()).map(|uri| Self::FileUri { uri })
    }

    pub fn android_saf_document_uri(uri: impl AsRef<str>) -> Result<Self, MediaSourceUriError> {
        AndroidSafDocumentUri::parse(uri).map(|uri| Self::AndroidSafDocumentUri { uri })
    }

    pub fn scene3d(scene: String) -> Result<Self, MediaSourceUriError> {
        if scene.len() > crate::MAX_SCENE3D_BYTES || crate::Scene3dDocument::parse(&scene).is_err()
        {
            return Err(MediaSourceUriError::InvalidScene);
        }
        Ok(Self::Scene3d { scene })
    }

    pub fn scene_document(&self) -> Option<&str> {
        match self {
            Self::Scene3d { scene } => Some(scene),
            _ => None,
        }
    }

    pub fn uri(&self) -> &str {
        match self {
            Self::FileUri { uri } => uri.as_str(),
            Self::AndroidSafDocumentUri { uri } => uri.as_str(),
            Self::ProjectFile { uri } => uri.as_str(),
            Self::Scene3d { .. } => "or-scene3d://",
        }
    }

    pub fn project_relative_path(&self) -> Option<&str> {
        match self {
            Self::ProjectFile { uri } => Some(uri.as_str()),
            _ => None,
        }
    }

    pub fn to_file_path(&self) -> Result<std::path::PathBuf, MediaSourceUriError> {
        match self {
            Self::FileUri { uri } => uri.to_file_path(),
            Self::AndroidSafDocumentUri { .. }
            | Self::ProjectFile { .. }
            | Self::Scene3d { .. } => Err(MediaSourceUriError::NotLocalFile),
        }
    }

    /// Resolves this reference against the directory holding the project file.
    ///
    /// A `FileUri` is already absolute; a `ProjectFile` becomes
    /// `<project_dir>/<relative path>`. Non-file sources have no path.
    pub fn resolve_path(&self, project_dir: &Path) -> Option<std::path::PathBuf> {
        match self {
            Self::FileUri { uri } => uri.to_file_path().ok(),
            Self::ProjectFile { uri } if is_valid_project_media_path(uri) => {
                let project_dir = absolute_project_dir(project_dir);
                Some(project_dir.join(uri))
            }
            _ => None,
        }
    }

    /// Whether this host can still see the bytes this reference names.
    ///
    /// Lives here rather than in a presentation layer because it is a question
    /// several surfaces have to answer the same way: the app draws a missing
    /// source as a warning on the library row, and `or media list` prints the same
    /// item, so a version that disagreed would tell one reader the file is there
    /// and another that it is gone.
    ///
    /// An Android SAF document is reported AVAILABLE: this process cannot describe
    /// the document without asking the provider, and claiming a file is missing
    /// because this host cannot check it would be worse than saying nothing.
    pub fn is_available(&self) -> bool {
        match self {
            Self::FileUri { .. } => self
                .to_file_path()
                .map(|path| path.exists())
                // A `file:` URI this platform cannot parse as a path is still a
                // file this host cannot see, and saying so is the honest answer.
                .unwrap_or(false),
            Self::ProjectFile { .. } => false,
            Self::AndroidSafDocumentUri { .. } | Self::Scene3d { .. } => true,
        }
    }
}

pub(crate) fn absolute_project_dir(project_dir: &Path) -> PathBuf {
    std::fs::canonicalize(project_dir).unwrap_or_else(|_| {
        if project_dir.is_absolute() {
            project_dir.to_path_buf()
        } else {
            std::env::current_dir()
                .unwrap_or_else(|_| PathBuf::from("."))
                .join(project_dir)
        }
    })
}

/// Returns the project-relative `media/...` path when `path` lives inside the
/// project's own media folder.
pub fn project_relative_media_path(path: &Path, project_dir: &Path) -> Option<String> {
    let dir = absolute_project_dir(project_dir);
    let relative = match std::fs::canonicalize(path) {
        Ok(canonical) => canonical.strip_prefix(&dir).ok()?.to_path_buf(),
        Err(_) => {
            let absolute = if path.is_absolute() {
                path.to_path_buf()
            } else {
                std::env::current_dir().ok()?.join(path)
            };
            absolute.strip_prefix(&dir).ok()?.to_path_buf()
        }
    };
    let relative = or_platform::portable_relative_path(&relative)?;
    is_valid_project_media_path(&relative).then_some(relative)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MediaSourceUriError {
    Invalid,
    InvalidSafDocumentUri,
    TooLong,
    NotLocalFile,
    InvalidScene,
}

/// What to do with one source that cannot be seen, given files to choose from.
///
/// The rule lives here rather than in either surface because both have to apply
/// it: the CLI walks a folder the caller names, and the app has a list of files a
/// folder picker returned. What they share is not the walking — it is the
/// decision, and a decision made twice is how one surface relinks a file the other
/// refuses.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum MissingSourceMatch {
    /// Exactly one candidate carries the source's file name.
    One(std::path::PathBuf),
    /// No candidate carries it, so there is nothing to apply.
    None,
    /// More than one does. The candidates are named because the answer the caller
    /// needs is WHICH, and picking for them is how a relink silently changes the
    /// picture while every clip still resolves.
    Ambiguous(Vec<std::path::PathBuf>),
}

/// The file name a source's URI ends in, if it has one.
///
/// A content URI or a stream has no name to match, and answering `None` is what
/// keeps that case out of the matcher rather than folded into "not found".
pub fn source_file_name(source: &MediaSourceRef) -> Option<std::ffi::OsString> {
    if let Some(name) = file_name_of_uri(source.uri()) {
        return Some(name.into());
    }
    source
        .to_file_path()
        .ok()
        .and_then(|path| path.file_name().map(|name| name.to_owned()))
}

/// The file name a `file:` URI ends in, read from its TEXT.
///
/// `source_file_name` is asked once per item by a library search and by the
/// missing-source walk, and `Url::parse` plus `to_file_path` cost 225 ns an item on
/// this host — 22.5 ms a keystroke over a hundred thousand items, where the scan
/// itself is 1 ms. Reading the last segment of the text gives the identical answer
/// for 35 ns.
///
/// `None` means "ask the URL parser instead", and it is returned whenever the text
/// cannot be trusted to mean what the parse would: a percent escape (`a%20b.mp4`
/// names `a b.mp4`), a scheme other than `file:`, or a path whose last segment is
/// not a plain file name. Falling back is the rule, not an optimisation missed.
fn file_name_of_uri(uri: &str) -> Option<&str> {
    let path = uri.strip_prefix("file://")?;
    if path.contains('%') || path.contains('?') || path.contains('#') {
        return None;
    }
    let trimmed = path.trim_end_matches('/');
    let name = trimmed.rsplit('/').next()?;
    (!name.is_empty() && name != "." && name != "..").then_some(name)
}

/// Whether a source's file name contains `needle`, case-insensitively.
///
/// The library's search is served here for the same reason the availability rule is:
/// the window filters the rows it has loaded and the CLI filters a page it asked for,
/// and two ways of deciding "does this item match" is how a search finds a file in
/// one surface and not the other. Matching is on the FILE NAME, because that is what
/// `source_file_name` can answer for every kind of source and what a person reads on
/// the row; a content URI has no name and therefore matches nothing but the empty
/// query, which is the honest answer rather than a silent miss.
///
/// Case folding is ASCII-only on purpose: it is the same rule `str::to_lowercase`
/// applies to the ASCII names this matches, it cannot allocate per character, and a
/// Turkish dotless i would otherwise make a search behave differently on one host.
#[must_use]
pub fn source_matches_query(source: &MediaSourceRef, needle: &str) -> bool {
    NameSearch::new(needle).is_some_and(|search| search.matches(source))
}

/// A needle prepared once, for a caller that asks it about many sources.
///
/// The rule is the same one [`source_matches_query`] applies; this exists because a
/// library search asks it once per item and the per-call form rebuilt the folded
/// needle and the file name for every one. Measured on this host over the shipped
/// matcher: 20 000 items cost 6.0 ms a keystroke and 100 000 cost 29 ms, against
/// 0.14 and 0.75 ms for the same comparison with the fold hoisted — so the cost was
/// never the scan, it was two allocations per item.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NameSearch {
    needle: String,
}

impl NameSearch {
    /// Prepares a needle, or `None` when it matches everything.
    ///
    /// `None` rather than a search that always answers true: a caller with no filter
    /// should not walk the library at all, and an empty needle is the absence of a
    /// question rather than a question with the answer "yes".
    #[must_use]
    pub fn new(needle: &str) -> Option<Self> {
        let needle = needle.trim();
        if needle.is_empty() {
            return None;
        }
        Some(Self {
            needle: needle.to_ascii_lowercase(),
        })
    }

    #[must_use]
    pub fn matches(&self, source: &MediaSourceRef) -> bool {
        let Some(name) = source_file_name(source) else {
            return false;
        };
        contains_ignoring_ascii_case(&name.to_string_lossy(), &self.needle)
    }
}

/// `haystack` contains `needle` where `needle` is already folded.
///
/// A byte-wise scan rather than `str::to_ascii_lowercase` of the haystack: folding
/// the name allocated a `String` per item, and the search only ever needs to know
/// whether the folded form CONTAINS the needle. Non-ASCII bytes are compared as they
/// are, which makes a non-ASCII name match only its own exact bytes — the same
/// answer the allocation form gives, since `to_ascii_lowercase` leaves those bytes
/// alone too.
fn contains_ignoring_ascii_case(haystack: &str, needle: &str) -> bool {
    let haystack = haystack.as_bytes();
    let needle = needle.as_bytes();
    if needle.is_empty() {
        return true;
    }
    if needle.len() > haystack.len() {
        return false;
    }
    haystack.windows(needle.len()).any(|window| {
        window
            .iter()
            .zip(needle)
            .all(|(left, right)| left.to_ascii_lowercase() == *right)
    })
}

/// Chooses the candidate a missing source should be relinked to.
///
/// Matching is by file NAME only, deliberately: a folder that moved keeps its
/// names, and anything cleverer (size, duration, similarity) would be a guess
/// dressed as a match. A name that appears twice is `Ambiguous`, never `One` of
/// the two, because the caller cannot see which is right and neither can this.
pub fn match_missing_source(
    source: &MediaSourceRef,
    candidates: impl IntoIterator<Item = std::path::PathBuf>,
) -> MissingSourceMatch {
    let Some(wanted) = source_file_name(source) else {
        return MissingSourceMatch::None;
    };
    let mut matched: Vec<std::path::PathBuf> = candidates
        .into_iter()
        .filter(|path| path.file_name().is_some_and(|name| name == wanted))
        .collect();
    matched.sort();
    matched.dedup();
    match matched.len() {
        0 => MissingSourceMatch::None,
        1 => MissingSourceMatch::One(matched.remove(0)),
        _ => MissingSourceMatch::Ambiguous(matched),
    }
}

impl fmt::Display for MediaSourceUriError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Invalid => "media source must be a valid local file URI",
            Self::InvalidSafDocumentUri => "media source must be a valid Android SAF document URI",
            Self::TooLong => "media source URI exceeds the configured byte limit",
            Self::NotLocalFile => "This media source is not a local file",
            Self::InvalidScene => "the 3D scene document is invalid or exceeds its size limit",
        })
    }
}

impl std::error::Error for MediaSourceUriError {}

/// Source, author, licence and attribution recorded for an imported media file.
///
/// Most media items name a catalogue asset through `asset_id`; a file produced
/// outside the catalogue (for example a locally synthesised music bed) has no
/// catalogue entry, so the credit travels with the media item instead.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MediaCredit {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attribution: Option<String>,
}

impl MediaCredit {
    pub fn is_valid(&self) -> bool {
        [
            self.url.as_deref(),
            self.author.as_deref(),
            self.license.as_deref(),
            self.attribution.as_deref(),
        ]
        .into_iter()
        .flatten()
        .all(|value| {
            !value.trim().is_empty()
                && value.len() <= MAX_MEDIA_CREDIT_TEXT_BYTES
                && !value.chars().any(char::is_control)
        })
    }
}

/// One persistent item in the project's ordered media library.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MediaItem {
    id: MediaId,
    source: MediaSourceRef,
    metadata: MediaMetadata,
    /// The catalogue asset these bytes came from, when OR produced them.
    ///
    /// A project stores the asset **id** rather than the licence text, so a licence
    /// corrected in a later build applies to every project that already uses the
    /// asset — which is the right direction for a legal fact, and the reason
    /// `or assets credits --project` can answer at all.
    ///
    /// Absent for an imported file, which names no catalogue entry. Omitted from
    /// the document when absent, so a project that uses no catalogue asset
    /// reserialises byte for byte as it did before this field existed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    asset_id: Option<String>,
    /// The resolution, frame rate and generation configuration when OR rendered
    /// these bytes from a MotionScene or another generated-video path.
    ///
    /// Absent for imported media and for every project written before this
    /// existed, so an old project opens unchanged and reserialises the same.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    generation: Option<crate::MediaGenerationMetadata>,
    /// Credit for a file whose provenance is not held by the catalogue.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    credit: Option<MediaCredit>,
}

impl MediaItem {
    pub fn new(
        id: MediaId,
        source: MediaSourceRef,
        metadata: MediaMetadata,
    ) -> Result<Self, MediaMetadataValidationError> {
        metadata.validate()?;
        Ok(Self {
            id,
            source,
            metadata,
            asset_id: None,
            generation: None,
            credit: None,
        })
    }

    /// Build a live 3D scene media item from a validated scene document.
    pub fn scene3d(id: MediaId, scene: String) -> Result<Self, crate::Scene3dError> {
        let document = crate::Scene3dDocument::parse(&scene)?;
        let duration = RationalTime::new(document.duration_ms as i64, 1000)
            .map_err(|_| crate::Scene3dError::InvalidField)?;
        let rate =
            RationalRate::new(document.fps, 1).map_err(|_| crate::Scene3dError::InvalidField)?;
        let width = NonZeroU32::new(document.width).ok_or(crate::Scene3dError::InvalidField)?;
        let height = NonZeroU32::new(document.height).ok_or(crate::Scene3dError::InvalidField)?;
        let metadata = MediaMetadata {
            format_names: vec!["or-scene3d".to_owned()],
            duration: Some(duration),
            file_size_bytes: scene.len() as u64,
            streams: vec![MediaStreamMetadata::Video(VideoStreamMetadata {
                index: 0,
                codec_name: Some("scene3d".to_owned()),
                width,
                height,
                pixel_format: Some("rgba".to_owned()),
                average_frame_rate: Some(rate),
                duration: Some(duration),
            })],
        };
        metadata
            .validate()
            .map_err(|_| crate::Scene3dError::InvalidField)?;
        Ok(Self {
            id,
            source: MediaSourceRef::Scene3d { scene },
            metadata,
            asset_id: None,
            generation: None,
            credit: None,
        })
    }

    /// The same item, recording the catalogue asset its bytes are.
    ///
    /// Refuses an id this build does not ship, and one whose catalogue entry has no
    /// file: a template is a recipe the editor applies, so linking it to imported
    /// bytes would credit a file nobody produced.
    pub fn with_asset_id(mut self, asset_id: &str) -> Result<Self, MediaMetadataValidationError> {
        self.asset_id = Some(asset_id.to_owned());
        self.validate()?;
        Ok(self)
    }

    /// The same item with another source reference, validated like an import.
    pub fn with_source(
        mut self,
        source: MediaSourceRef,
    ) -> Result<Self, MediaMetadataValidationError> {
        self.source = source;
        self.validate()?;
        Ok(self)
    }

    /// Records (or clears) source/author/licence/attribution for the bytes.
    pub fn with_credit(
        mut self,
        credit: Option<MediaCredit>,
    ) -> Result<Self, MediaMetadataValidationError> {
        if credit.as_ref().is_some_and(|value| !value.is_valid()) {
            return Err(MediaMetadataValidationError::Invalid);
        }
        self.credit = credit;
        self.validate()?;
        Ok(self)
    }

    pub fn credit(&self) -> Option<&MediaCredit> {
        self.credit.as_ref()
    }

    /// Keeps the credit of the item this one replaces when none is restated.
    pub fn inheriting_credit_of(
        mut self,
        prior: &Self,
    ) -> Result<Self, MediaMetadataValidationError> {
        if self.credit.is_none() {
            self.credit.clone_from(&prior.credit);
            self.validate()?;
        }
        Ok(self)
    }

    /// The same item, keeping the catalogue credit of the item it replaces.
    ///
    /// A relink names a new file and says nothing about which catalogue entry the
    /// bytes are, so a verb that does not restate the credit must not delete it —
    /// the same rule a transform gesture follows for a grade. A caller that does
    /// restate an id wins, because it is the one that knows what it relinked to.
    pub fn inheriting_asset_of(
        mut self,
        prior: &Self,
    ) -> Result<Self, MediaMetadataValidationError> {
        if self.asset_id.is_none() {
            self.asset_id.clone_from(&prior.asset_id);
            self.validate()?;
        }
        Ok(self)
    }

    pub const fn id(&self) -> MediaId {
        self.id
    }

    pub fn source(&self) -> &MediaSourceRef {
        &self.source
    }

    pub fn metadata(&self) -> &MediaMetadata {
        &self.metadata
    }

    /// The catalogue asset id these bytes are, when OR produced them.
    pub fn asset_id(&self) -> Option<&str> {
        self.asset_id.as_deref()
    }

    /// Project-relative `media/...` path when this is an audio item stored in
    /// (or already pointing into) the project's own media folder.
    pub fn project_audio_relative_path(&self, project_dir: &Path) -> Option<String> {
        if !self.metadata.is_audio_only() {
            return None;
        }
        match &self.source {
            MediaSourceRef::ProjectFile { uri } => {
                is_valid_project_media_path(uri).then(|| uri.clone())
            }
            MediaSourceRef::FileUri { .. } => {
                let path = self.source.to_file_path().ok()?;
                project_relative_media_path(&path, project_dir)
            }
            MediaSourceRef::AndroidSafDocumentUri { .. } | MediaSourceRef::Scene3d { .. } => None,
        }
    }

    /// The project-relative `media/...` path when these bytes are any
    /// project-owned media (audio, video or still), originally copied into
    /// the project's own `media/` folder or generated there by a converter.
    pub fn project_owned_media_relative_path(&self, project_dir: &Path) -> Option<String> {
        match &self.source {
            MediaSourceRef::ProjectFile { uri } => {
                is_valid_project_media_path(uri).then(|| uri.clone())
            }
            MediaSourceRef::FileUri { .. } => {
                let path = self.source.to_file_path().ok()?;
                project_relative_media_path(&path, project_dir)
            }
            MediaSourceRef::AndroidSafDocumentUri { .. } | MediaSourceRef::Scene3d { .. } => None,
        }
    }

    /// The relative path and actual file for any project-owned media.
    pub fn project_owned_media_file(&self, project_dir: &Path) -> Option<(String, PathBuf)> {
        let relative = self.project_owned_media_relative_path(project_dir)?;
        let path = absolute_project_dir(project_dir).join(&relative);
        Some((relative, path))
    }

    /// What produced these bytes, when OR generated them.
    pub fn generation(&self) -> Option<&crate::MediaGenerationMetadata> {
        self.generation.as_ref()
    }

    /// Records (or clears) the generation metadata on this media item.
    pub fn with_generation(
        mut self,
        generation: Option<crate::MediaGenerationMetadata>,
    ) -> Result<Self, MediaMetadataValidationError> {
        if generation.as_ref().is_some_and(|value| !value.is_valid()) {
            return Err(MediaMetadataValidationError::Invalid);
        }
        self.generation = generation;
        self.validate()?;
        Ok(self)
    }

    /// Whether every fact this item states is one a build can still read.
    ///
    /// `new` and `from_asset` validate, but a decoded document arrives through
    /// serde, so the project codec calls this on every item it reads. An id this
    /// build does not ship is refused rather than kept: a credit for an asset
    /// nobody can look up is a line a person cannot check.
    pub fn validate(&self) -> Result<(), MediaMetadataValidationError> {
        self.metadata.validate()?;
        match &self.source {
            MediaSourceRef::Scene3d { scene } if crate::Scene3dDocument::parse(scene).is_err() => {
                return Err(MediaMetadataValidationError::Invalid);
            }
            MediaSourceRef::ProjectFile { uri } if !is_valid_project_media_path(uri) => {
                return Err(MediaMetadataValidationError::Invalid);
            }
            _ => {}
        }
        if self
            .credit
            .as_ref()
            .is_some_and(|credit| !credit.is_valid())
        {
            return Err(MediaMetadataValidationError::Invalid);
        }
        if let Some(asset_id) = self.asset_id.as_deref() {
            if asset_id.is_empty()
                || asset_id.len() > MAX_MEDIA_ASSET_ID_BYTES
                || !asset_id.is_ascii()
            {
                return Err(MediaMetadataValidationError::InvalidAsset);
            }
            let Some(entry) = crate::asset_entry(asset_id) else {
                return Err(MediaMetadataValidationError::UnknownAsset);
            };
            if entry.source.bytes == 0 || entry.source.sha256.is_empty() {
                return Err(MediaMetadataValidationError::AssetHasNoFile);
            }
        }
        if let Some(generation) = self.generation.as_ref()
            && !generation.is_valid()
        {
            return Err(MediaMetadataValidationError::Invalid);
        }
        Ok(())
    }
}

fn validate_v4(uuid: Uuid) -> Result<Uuid, UuidV4ParseError> {
    if uuid.get_version() == Some(Version::Random) {
        Ok(uuid)
    } else {
        Err(UuidV4ParseError::NotVersion4)
    }
}

/// Control-plane metadata returned by a read-only local media probe.
///
/// The source path and arbitrary container tags are intentionally omitted.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct MediaMetadata {
    format_names: Vec<String>,
    duration: Option<RationalTime>,
    file_size_bytes: u64,
    streams: Vec<MediaStreamMetadata>,
}

impl MediaMetadata {
    pub(crate) fn from_probe(
        format_names: Vec<String>,
        duration: Option<RationalTime>,
        file_size_bytes: u64,
        streams: Vec<MediaStreamMetadata>,
    ) -> Self {
        Self {
            format_names,
            duration,
            file_size_bytes,
            streams,
        }
    }

    pub fn format_names(&self) -> &[String] {
        &self.format_names
    }

    pub const fn duration(&self) -> Option<RationalTime> {
        self.duration
    }

    pub const fn file_size_bytes(&self) -> u64 {
        self.file_size_bytes
    }

    pub fn streams(&self) -> &[MediaStreamMetadata] {
        &self.streams
    }

    pub fn has_audio(&self) -> bool {
        self.streams
            .iter()
            .any(|stream| matches!(stream, MediaStreamMetadata::Audio(_)))
    }

    pub fn has_video(&self) -> bool {
        self.streams
            .iter()
            .any(|stream| matches!(stream, MediaStreamMetadata::Video(_)))
    }

    /// Audio without a picture: the media kind the project can store in its
    /// own `media/` folder without duplicating a video source.
    pub fn is_audio_only(&self) -> bool {
        self.has_audio() && !self.has_video()
    }

    pub fn validate(&self) -> Result<(), MediaMetadataValidationError> {
        if self.format_names.len() > MAX_MEDIA_FORMAT_NAMES
            || self
                .format_names
                .iter()
                .any(|value| value.len() > MAX_MEDIA_FORMAT_NAME_BYTES)
            || self.streams.len() > MAX_MEDIA_STREAMS
            || self.duration.is_some_and(RationalTime::is_negative)
        {
            return Err(MediaMetadataValidationError::Invalid);
        }
        for stream in &self.streams {
            let valid = match stream {
                MediaStreamMetadata::Video(stream) => {
                    bounded_optional(stream.codec_name.as_deref(), MAX_MEDIA_CODEC_NAME_BYTES)
                        && bounded_optional(
                            stream.pixel_format.as_deref(),
                            MAX_MEDIA_PIXEL_FORMAT_BYTES,
                        )
                        && stream.duration.is_none_or(|time| !time.is_negative())
                }
                MediaStreamMetadata::Audio(stream) => {
                    bounded_optional(stream.codec_name.as_deref(), MAX_MEDIA_CODEC_NAME_BYTES)
                        && bounded_optional(
                            stream.channel_layout.as_deref(),
                            MAX_MEDIA_CHANNEL_LAYOUT_BYTES,
                        )
                        && stream.duration.is_none_or(|time| !time.is_negative())
                }
                MediaStreamMetadata::Other(stream) => {
                    bounded_optional(stream.codec_name.as_deref(), MAX_MEDIA_CODEC_NAME_BYTES)
                        && bounded_optional(
                            stream.codec_type.as_deref(),
                            MAX_MEDIA_CODEC_TYPE_BYTES,
                        )
                }
            };
            if !valid {
                return Err(MediaMetadataValidationError::Invalid);
            }
        }
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MediaMetadataRepr {
    #[serde(deserialize_with = "deserialize_bounded_format_names")]
    format_names: Vec<String>,
    #[serde(default, deserialize_with = "deserialize_nonnegative_duration")]
    duration: Option<RationalTime>,
    file_size_bytes: u64,
    #[serde(deserialize_with = "deserialize_bounded_streams")]
    streams: Vec<MediaStreamMetadata>,
}

impl<'de> Deserialize<'de> for MediaMetadata {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let repr = MediaMetadataRepr::deserialize(deserializer)?;
        let metadata = Self {
            format_names: repr.format_names,
            duration: repr.duration,
            file_size_bytes: repr.file_size_bytes,
            streams: repr.streams,
        };
        metadata.validate().map_err(serde::de::Error::custom)?;
        Ok(metadata)
    }
}

fn deserialize_bounded_format_names<'de, D>(deserializer: D) -> Result<Vec<String>, D::Error>
where
    D: Deserializer<'de>,
{
    let values: Vec<String> =
        deserialize_limited_vec(deserializer, MAX_MEDIA_FORMAT_NAMES, "format names")?;
    if values
        .iter()
        .any(|value| value.len() > MAX_MEDIA_FORMAT_NAME_BYTES)
    {
        return Err(serde::de::Error::custom(
            "format names exceed media metadata limits",
        ));
    }
    Ok(values)
}

fn deserialize_bounded_streams<'de, D>(
    deserializer: D,
) -> Result<Vec<MediaStreamMetadata>, D::Error>
where
    D: Deserializer<'de>,
{
    deserialize_limited_vec(deserializer, MAX_MEDIA_STREAMS, "media streams")
}

pub(crate) fn deserialize_limited_vec<'de, D, T>(
    deserializer: D,
    max_items: usize,
    label: &'static str,
) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    struct LimitedVecVisitor<T> {
        max_items: usize,
        label: &'static str,
        marker: std::marker::PhantomData<T>,
    }

    impl<'de, T: Deserialize<'de>> Visitor<'de> for LimitedVecVisitor<T> {
        type Value = Vec<T>;

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(formatter, "at most {} {}", self.max_items, self.label)
        }

        fn visit_seq<A>(self, mut sequence: A) -> Result<Self::Value, A::Error>
        where
            A: SeqAccess<'de>,
        {
            let capacity = sequence.size_hint().unwrap_or(0).min(self.max_items);
            let mut values = Vec::with_capacity(capacity);
            while let Some(value) = sequence.next_element()? {
                if values.len() == self.max_items {
                    return Err(serde::de::Error::custom(format!(
                        "{} exceed configured limit",
                        self.label
                    )));
                }
                values.push(value);
            }
            Ok(values)
        }
    }

    deserializer.deserialize_seq(LimitedVecVisitor {
        max_items,
        label,
        marker: std::marker::PhantomData,
    })
}

pub(crate) fn deserialize_codec_name<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: Deserializer<'de>,
{
    deserialize_bounded_optional_string(deserializer, MAX_MEDIA_CODEC_NAME_BYTES, "codec name")
}

pub(crate) fn deserialize_codec_type<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: Deserializer<'de>,
{
    deserialize_bounded_optional_string(deserializer, MAX_MEDIA_CODEC_TYPE_BYTES, "codec type")
}

pub(crate) fn deserialize_pixel_format<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: Deserializer<'de>,
{
    deserialize_bounded_optional_string(deserializer, MAX_MEDIA_PIXEL_FORMAT_BYTES, "pixel format")
}

pub(crate) fn deserialize_channel_layout<'de, D>(
    deserializer: D,
) -> Result<Option<String>, D::Error>
where
    D: Deserializer<'de>,
{
    deserialize_bounded_optional_string(
        deserializer,
        MAX_MEDIA_CHANNEL_LAYOUT_BYTES,
        "channel layout",
    )
}

fn deserialize_bounded_optional_string<'de, D>(
    deserializer: D,
    max_bytes: usize,
    label: &'static str,
) -> Result<Option<String>, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Option::<String>::deserialize(deserializer)?;
    if value.as_ref().is_some_and(|value| value.len() > max_bytes) {
        return Err(serde::de::Error::custom(format!(
            "{label} exceeds configured byte limit"
        )));
    }
    Ok(value)
}

fn bounded_optional(value: Option<&str>, max_bytes: usize) -> bool {
    value.is_none_or(|value| value.len() <= max_bytes)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MediaMetadataValidationError {
    Invalid,
    /// The recorded catalogue id is malformed rather than merely unknown.
    InvalidAsset,
    /// The recorded catalogue id is not an asset this build ships.
    UnknownAsset,
    /// The catalogue entry is a recipe rather than a file.
    AssetHasNoFile,
}

impl fmt::Display for MediaMetadataValidationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Invalid => "media metadata is invalid or exceeds a configured bound",
            Self::InvalidAsset => "the catalogue asset id is malformed",
            Self::UnknownAsset => "this build ships no catalogue asset with that id",
            Self::AssetHasNoFile => {
                "that catalogue entry is a recipe with no file, so it cannot be \
                 recorded as the bytes of an imported file"
            }
        })
    }
}

impl MediaMetadataValidationError {
    /// The sentence to print when the problem is a catalogue id rather than the
    /// probed file: which of the three id faults it is, in words a person can act on.
    pub const fn invalid_asset_message(self) -> &'static str {
        match self {
            Self::InvalidAsset | Self::UnknownAsset | Self::AssetHasNoFile => self.as_str(),
            Self::Invalid => "media metadata is invalid or exceeds a configured bound",
        }
    }

    const fn as_str(self) -> &'static str {
        match self {
            Self::Invalid => "media metadata is invalid or exceeds a configured bound",
            Self::InvalidAsset => "the catalogue asset id is malformed",
            Self::UnknownAsset => "this build ships no catalogue asset with that id",
            Self::AssetHasNoFile => {
                "that catalogue entry is a recipe with no file, so it cannot be \
                 recorded as the bytes of an imported file"
            }
        }
    }
}

impl std::error::Error for MediaMetadataValidationError {}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    content = "metadata",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum MediaStreamMetadata {
    Video(VideoStreamMetadata),
    Audio(AudioStreamMetadata),
    Other(OtherStreamMetadata),
}

impl MediaStreamMetadata {
    pub const fn index(&self) -> u32 {
        match self {
            Self::Video(stream) => stream.index,
            Self::Audio(stream) => stream.index,
            Self::Other(stream) => stream.index,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VideoStreamMetadata {
    index: u32,
    #[serde(deserialize_with = "deserialize_codec_name")]
    codec_name: Option<String>,
    width: NonZeroU32,
    height: NonZeroU32,
    #[serde(deserialize_with = "deserialize_pixel_format")]
    pixel_format: Option<String>,
    average_frame_rate: Option<RationalRate>,
    #[serde(default, deserialize_with = "deserialize_nonnegative_duration")]
    duration: Option<RationalTime>,
}

impl VideoStreamMetadata {
    pub(crate) fn from_probe(
        index: u32,
        codec_name: Option<String>,
        width: NonZeroU32,
        height: NonZeroU32,
        pixel_format: Option<String>,
        average_frame_rate: Option<RationalRate>,
        duration: Option<RationalTime>,
    ) -> Self {
        Self {
            index,
            codec_name,
            width,
            height,
            pixel_format,
            average_frame_rate,
            duration,
        }
    }

    pub const fn index(&self) -> u32 {
        self.index
    }

    pub fn codec_name(&self) -> Option<&str> {
        self.codec_name.as_deref()
    }

    pub const fn width(&self) -> u32 {
        self.width.get()
    }

    pub const fn height(&self) -> u32 {
        self.height.get()
    }

    pub fn pixel_format(&self) -> Option<&str> {
        self.pixel_format.as_deref()
    }

    pub const fn average_frame_rate(&self) -> Option<RationalRate> {
        self.average_frame_rate
    }

    pub const fn duration(&self) -> Option<RationalTime> {
        self.duration
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AudioStreamMetadata {
    index: u32,
    #[serde(deserialize_with = "deserialize_codec_name")]
    codec_name: Option<String>,
    sample_rate: Option<NonZeroU32>,
    channels: Option<NonZeroU32>,
    #[serde(deserialize_with = "deserialize_channel_layout")]
    channel_layout: Option<String>,
    #[serde(default, deserialize_with = "deserialize_nonnegative_duration")]
    duration: Option<RationalTime>,
}

impl AudioStreamMetadata {
    pub(crate) fn from_probe(
        index: u32,
        codec_name: Option<String>,
        sample_rate: Option<NonZeroU32>,
        channels: Option<NonZeroU32>,
        channel_layout: Option<String>,
        duration: Option<RationalTime>,
    ) -> Self {
        Self {
            index,
            codec_name,
            sample_rate,
            channels,
            channel_layout,
            duration,
        }
    }

    pub const fn index(&self) -> u32 {
        self.index
    }

    pub fn codec_name(&self) -> Option<&str> {
        self.codec_name.as_deref()
    }

    pub fn sample_rate(&self) -> Option<u32> {
        self.sample_rate.map(NonZeroU32::get)
    }

    pub fn channels(&self) -> Option<u32> {
        self.channels.map(NonZeroU32::get)
    }

    pub fn channel_layout(&self) -> Option<&str> {
        self.channel_layout.as_deref()
    }

    pub const fn duration(&self) -> Option<RationalTime> {
        self.duration
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OtherStreamMetadata {
    index: u32,
    #[serde(deserialize_with = "deserialize_codec_type")]
    codec_type: Option<String>,
    #[serde(deserialize_with = "deserialize_codec_name")]
    codec_name: Option<String>,
}

impl OtherStreamMetadata {
    pub(crate) fn from_probe(
        index: u32,
        codec_type: Option<String>,
        codec_name: Option<String>,
    ) -> Self {
        Self {
            index,
            codec_type,
            codec_name,
        }
    }

    pub const fn index(&self) -> u32 {
        self.index
    }

    pub fn codec_type(&self) -> Option<&str> {
        self.codec_type.as_deref()
    }

    pub fn codec_name(&self) -> Option<&str> {
        self.codec_name.as_deref()
    }
}

fn deserialize_nonnegative_duration<'de, D>(
    deserializer: D,
) -> Result<Option<RationalTime>, D::Error>
where
    D: Deserializer<'de>,
{
    let duration = Option::<RationalTime>::deserialize(deserializer)?;
    if duration.is_some_and(|value| value.numerator() < 0) {
        return Err(serde::de::Error::custom("duration must be nonnegative"));
    }
    Ok(duration)
}

/// Parses nonnegative decimal seconds without a floating-point conversion.
pub(crate) fn parse_decimal_duration(value: &str) -> Result<RationalTime, DecimalDurationError> {
    let (whole, fractional) = value.split_once('.').unwrap_or((value, ""));
    if whole.is_empty()
        || !whole.bytes().all(|byte| byte.is_ascii_digit())
        || (!fractional.is_empty() && !fractional.bytes().all(|byte| byte.is_ascii_digit()))
        || value.starts_with('+')
        || value.starts_with('-')
        || (value.contains('.') && fractional.is_empty())
    {
        return Err(DecimalDurationError::Invalid);
    }
    if fractional.len() > MAX_DECIMAL_FRACTION_DIGITS {
        return Err(DecimalDurationError::TooPrecise);
    }

    let scale = 10_u32
        .checked_pow(fractional.len() as u32)
        .ok_or(DecimalDurationError::Overflow)?;
    let whole = whole
        .parse::<i128>()
        .map_err(|_| DecimalDurationError::Overflow)?;
    let fraction = if fractional.is_empty() {
        0
    } else {
        fractional
            .parse::<i128>()
            .map_err(|_| DecimalDurationError::Overflow)?
    };
    let numerator = whole
        .checked_mul(i128::from(scale))
        .and_then(|whole| whole.checked_add(fraction))
        .ok_or(DecimalDurationError::Overflow)?;
    let numerator = i64::try_from(numerator).map_err(|_| DecimalDurationError::Overflow)?;
    RationalTime::new(numerator, scale).map_err(|_| DecimalDurationError::Overflow)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum DecimalDurationError {
    Invalid,
    TooPrecise,
    Overflow,
}

#[cfg(test)]
mod tests {
    use super::{
        AndroidSafDocumentUri, AudioStreamMetadata, DecimalDurationError,
        MAX_MEDIA_CHANNEL_LAYOUT_BYTES, MAX_MEDIA_CODEC_NAME_BYTES, MAX_MEDIA_CODEC_TYPE_BYTES,
        MAX_MEDIA_FORMAT_NAME_BYTES, MAX_MEDIA_FORMAT_NAMES, MAX_MEDIA_PIXEL_FORMAT_BYTES,
        MAX_MEDIA_SOURCE_URI_BYTES, MAX_MEDIA_STREAMS, MediaId, MediaMetadata, MediaSourceRef,
        MediaSourceUri, MediaSourceUriError, MediaStreamMetadata, OtherStreamMetadata,
        VideoStreamMetadata, parse_decimal_duration,
    };
    use crate::{RationalRate, RationalTime};

    /// One matcher, so the CLI and the app cannot disagree about a moved folder.
    ///
    /// The two surfaces find their candidates differently — a walk for the CLI, a
    /// folder picker's file list for the app — but the DECISION must be one
    /// function: a rule applied twice is a rule that eventually differs, and the
    /// difference here is a relinked file, not a sentence.
    #[test]
    fn a_missing_source_matches_one_file_by_name_or_refuses_an_ambiguous_one() {
        use super::{MissingSourceMatch, match_missing_source, source_file_name};

        // The paths are built under the temporary directory rather than written
        // out, because `MediaSourceRef::from_file_path` requires an ABSOLUTE path
        // and `/archive/clip.mp4` is not one on Windows: it has no drive letter, so
        // the reference itself is refused and the lane never reaches the matcher.
        // The Windows workspace gate found that, which is what it is for.
        let root = std::env::temp_dir().join("or-missing-source-match");
        let source = MediaSourceRef::from_file_path(root.join("archive").join("clip.mp4"))
            .expect("a reference");
        assert_eq!(
            source_file_name(&source),
            Some(std::ffi::OsString::from("clip.mp4"))
        );
        let one = root.join("new").join("clip.mp4");
        assert_eq!(
            match_missing_source(&source, [one.clone()]),
            MissingSourceMatch::One(one.clone())
        );
        assert_eq!(
            match_missing_source(&source, [root.join("new").join("other.mp4")]),
            MissingSourceMatch::None
        );
        // Two files of that name is the answer a caller must not receive a guess
        // for: relinking the wrong one changes the picture and leaves the project
        // reporting itself healthy.
        let first = root.join("a").join("clip.mp4");
        let second = root.join("b").join("clip.mp4");
        assert_eq!(
            match_missing_source(&source, [second.clone(), first.clone()]),
            MissingSourceMatch::Ambiguous(vec![first.clone(), second.clone()])
        );
        // The SAME path twice is one candidate, not an ambiguity: a picker that
        // returned a duplicate is not a second copy of the file.
        assert_eq!(
            match_missing_source(&source, [first.clone(), first.clone()]),
            MissingSourceMatch::One(first.clone())
        );
        // A content URI has no name to match, and that is not "not found": it is a
        // source no matcher can answer, so it stays `None` and out of the way.
        let saf = MediaSourceRef::android_saf_document_uri(
            "content://com.android.providers.media.documents/document/video%3A42",
        )
        .expect("a SAF reference");
        assert_eq!(source_file_name(&saf), None);
        assert_eq!(
            match_missing_source(&saf, [first]),
            MissingSourceMatch::None
        );
    }

    /// The availability answer is the core's, and it says three different things.
    ///
    /// It moved out of the app bridge because two surfaces ask it — the library row
    /// draws a warning and `or media list` prints a note — and a second copy is how
    /// The name read off the URI text is the name the URL parser gives, for every
    /// shape this fast path claims, and `None` — meaning "ask the parser" — for the
    /// shapes it does not.
    #[test]
    fn the_file_name_fast_path_agrees_with_the_parser_and_declines_the_rest() {
        let parsed = |source: &MediaSourceRef| {
            source
                .to_file_path()
                .ok()
                .and_then(|path| path.file_name().map(|name| name.to_owned()))
        };
        // Built from PATHS under temp_dir, never from a literal `file:///...`: a URI
        // with no drive letter is not a path this platform can resolve, so the parser
        // answers `None` on Windows and the lane would be comparing against that.
        let root = std::env::temp_dir().join("or-name-fast-path");
        for path in [
            root.join("clip.mp4"),
            root.join("two words.mp4"),
            root.join("sub").join("folder").join("clip.mp4"),
        ] {
            let source = MediaSourceRef::from_file_path(&path).expect("a local reference");
            assert_eq!(
                super::source_file_name(&source),
                parsed(&source),
                "{} must read the same name the parser does",
                path.display()
            );
        }

        // The shapes the fast path must REFUSE rather than guess about, checked on
        // the helper directly: a percent escape, a query, a fragment, another scheme,
        // and a trailing separator with no name of its own.
        for refused in [
            "file:///library/two%20words.mp4",
            "file:///library/a?b.mp4",
            "file:///library/a#b.mp4",
            "content://com.android.providers/document/1",
            "file://",
            "file:///library/..",
        ] {
            assert!(
                super::file_name_of_uri(refused).is_none(),
                "{refused} must fall back to the parser"
            );
        }
        assert_eq!(
            super::file_name_of_uri("file:///library/clip.mp4"),
            Some("clip.mp4")
        );
        // A percent escape that the parser WOULD resolve differently: this is the
        // shape the whole fallback exists for, and it is asserted through the helper
        // and the parser rather than through a decoded name — `MediaSourceRef::
        // local_file` refuses a `file:///library/...` URI on Windows, where a path
        // needs a drive letter, so a literal one cannot be the fixture here.
        assert!(super::file_name_of_uri("file:///library/two%20words.mp4").is_none());
        assert_eq!(
            super::source_file_name(
                &MediaSourceRef::from_file_path(std::env::temp_dir().join("two words.mp4"))
                    .expect("a reference")
            ),
            Some(std::ffi::OsString::from("two words.mp4")),
            "a name with a space reads as the space, whatever the platform"
        );
    }

    /// one reader learns a file is gone while another is told it will play.
    #[test]
    fn a_source_is_available_exactly_when_this_host_can_see_it() {
        let scratch = std::env::temp_dir().join(format!(
            "or-source-availability-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|value| value.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&scratch).expect("scratch directory");
        let present = scratch.join("present.mp4");
        std::fs::write(&present, b"bytes").expect("write the file");

        let here = MediaSourceRef::from_file_path(&present).expect("a local reference");
        assert!(here.is_available(), "a file that exists is available");
        std::fs::remove_file(&present).expect("remove the file");
        assert!(!here.is_available(), "a file that is gone is not");

        // An Android SAF document is AVAILABLE by policy, not by accident: this
        // process cannot describe the document without asking the provider, and
        // calling it missing because this host cannot check it would be worse than
        // saying nothing.
        let saf = MediaSourceRef::android_saf_document_uri(
            "content://com.android.providers.media.documents/document/video%3A42",
        )
        .expect("a SAF reference");
        assert!(saf.is_available());
        let _ = std::fs::remove_dir_all(scratch);
    }
    use std::{num::NonZeroU32, str::FromStr};
    use uuid::Uuid;

    #[test]
    fn media_id_generates_formats_parses_and_round_trips() {
        let id = MediaId::generate();
        let text = id.to_string();
        assert_eq!(
            Uuid::parse_str(&text).unwrap().get_version(),
            Some(uuid::Version::Random)
        );
        assert_eq!(MediaId::from_str(&text).unwrap(), id);
        assert_eq!(
            serde_json::from_str::<MediaId>(&serde_json::to_string(&id).unwrap()).unwrap(),
            id
        );
    }

    #[test]
    fn media_id_rejects_malformed_and_non_v4_values() {
        assert!(MediaId::from_str("not-a-uuid").is_err());
        assert!(
            serde_json::from_str::<MediaId>("\"00000000-0000-0000-0000-000000000001\"").is_err()
        );
    }

    #[test]
    fn source_uri_accepts_local_file_uris_and_rejects_other_or_unbounded_sources() {
        let source = MediaSourceRef::local_file("file:///tmp/a%20clip.mkv").unwrap();
        assert_eq!(source.uri(), "file:///tmp/a%20clip.mkv");
        assert_eq!(
            serde_json::to_value(source).unwrap()["kind"],
            "local_file",
            "the v2-v6 file source spelling remains unchanged"
        );
        for uri in [
            "https://example.com/video.mkv",
            "file://remote.example/video.mkv",
            "file:///tmp/video.mkv?download=1",
            "file:///tmp/video.mkv#fragment",
            "file:///tmp/%ZZ.mkv",
        ] {
            assert_eq!(
                MediaSourceUri::parse(uri),
                Err(MediaSourceUriError::Invalid),
                "{uri}"
            );
        }
        let long = format!("file:///{}", "a".repeat(MAX_MEDIA_SOURCE_URI_BYTES));
        assert_eq!(
            MediaSourceUri::parse(long),
            Err(MediaSourceUriError::TooLong)
        );
    }

    #[test]
    fn foreign_absolute_file_uris_stay_valid_even_when_they_cannot_be_native_paths() {
        // A project written on macOS, Linux or Windows has to open anywhere it
        // travels to. The URI must therefore be validated structurally, not by
        // asking this host whether it can turn the path into a native one.
        for uri in [
            "file:///home/huou07/Videos/clip.mp4",
            "file:///Users/meomeo/Movies/clip.mp4",
            "file:///C:/Users/hp/Videos/clip.mp4",
            "file:///media/usb/Video%20with%20spaces.mkv",
        ] {
            let parsed = MediaSourceUri::parse(uri).expect(uri);
            assert_eq!(parsed.as_str(), uri);
        }
        // A relative file URI is still invalid: a project source is absolute.
        assert_eq!(
            MediaSourceUri::parse("file:clip.mp4"),
            Err(MediaSourceUriError::Invalid)
        );
        assert_eq!(
            MediaSourceUri::parse("file:///"),
            Err(MediaSourceUriError::Invalid)
        );
    }

    #[test]
    fn saf_document_uris_are_strict_persistent_identities_without_filesystem_paths() {
        let uri = "content://com.android.providers.media.documents/document/video%3A42";
        let source = MediaSourceRef::android_saf_document_uri(uri).unwrap();
        assert_eq!(source.uri(), uri);
        assert_eq!(
            serde_json::to_value(&source).unwrap(),
            serde_json::json!({"kind":"android_saf_document_uri", "uri":uri})
        );
        assert_eq!(
            serde_json::from_value::<MediaSourceRef>(serde_json::to_value(&source).unwrap())
                .unwrap(),
            source
        );
        assert_eq!(
            source.to_file_path(),
            Err(MediaSourceUriError::NotLocalFile)
        );

        for uri in [
            "file:///tmp/a.mkv",
            "content://provider",
            "content://provider/not-a-document/42",
            "content://provider/document/",
            "content://user@provider/document/a",
            "content://provider/document/a?download=1",
            "content://provider/document/a#fragment",
            "content://provider/document/%ZZ",
        ] {
            assert_eq!(
                AndroidSafDocumentUri::parse(uri),
                Err(MediaSourceUriError::InvalidSafDocumentUri),
                "{uri}"
            );
        }
        let long = format!(
            "content://provider/document/{}",
            "a".repeat(MAX_MEDIA_SOURCE_URI_BYTES)
        );
        assert_eq!(
            AndroidSafDocumentUri::parse(long),
            Err(MediaSourceUriError::TooLong)
        );
    }

    #[test]
    fn local_file_source_converts_back_to_a_native_path_with_unicode_and_spaces() {
        let path = std::env::temp_dir().join("Opencut preview-媒体 clip.mov");
        let uri = url::Url::from_file_path(&path).unwrap();
        let source = MediaSourceRef::local_file(uri.as_str()).unwrap();
        assert_eq!(source.to_file_path().unwrap(), path);
    }

    #[test]
    fn native_file_path_source_encodes_unicode_and_spaces_without_loss() {
        let path = std::env::temp_dir().join("Opencut preview-媒体 clip.mov");
        let source = MediaSourceRef::from_file_path(&path).unwrap();
        assert_eq!(source.to_file_path().unwrap(), path);
        assert!(source.uri().starts_with("file:"));
        assert!(source.uri().contains("%20"));
    }

    #[test]
    fn decimal_seconds_parse_exactly_without_float_round_trips() {
        for (input, expected) in [
            ("0", (0, 1)),
            ("1", (1, 1)),
            ("1.5", (3, 2)),
            ("0.001", (1, 1000)),
            ("10.125", (81, 8)),
        ] {
            assert_eq!(
                parse_decimal_duration(input).unwrap(),
                RationalTime::new(expected.0, expected.1).unwrap(),
                "{input}"
            );
        }
    }

    #[test]
    fn decimal_seconds_reject_invalid_signs_precision_and_overflow() {
        for input in ["", "NaN", "inf", "1e3", "1.", ".5", "-0.5", "+1"] {
            assert_eq!(
                parse_decimal_duration(input),
                Err(DecimalDurationError::Invalid)
            );
        }
        assert_eq!(
            parse_decimal_duration("0.1234567890"),
            Err(DecimalDurationError::TooPrecise)
        );
        assert_eq!(
            parse_decimal_duration("9223372036854775808"),
            Err(DecimalDurationError::Overflow)
        );
    }

    #[test]
    fn media_metadata_serde_round_trips_the_or_contract() {
        let metadata = MediaMetadata::from_probe(
            vec!["matroska".to_owned(), "webm".to_owned()],
            Some(RationalTime::new(3, 2).unwrap()),
            1024,
            vec![
                MediaStreamMetadata::Video(VideoStreamMetadata::from_probe(
                    0,
                    Some("ffv1".to_owned()),
                    NonZeroU32::new(16).unwrap(),
                    NonZeroU32::new(16).unwrap(),
                    Some("yuv420p".to_owned()),
                    Some(RationalRate::new(24, 1).unwrap()),
                    Some(RationalTime::new(3, 2).unwrap()),
                )),
                MediaStreamMetadata::Audio(AudioStreamMetadata::from_probe(
                    1,
                    Some("pcm_s16le".to_owned()),
                    NonZeroU32::new(48_000),
                    NonZeroU32::new(2),
                    Some("stereo".to_owned()),
                    Some(RationalTime::new(3, 2).unwrap()),
                )),
                MediaStreamMetadata::Other(OtherStreamMetadata::from_probe(
                    2,
                    Some("subtitle".to_owned()),
                    Some("subrip".to_owned()),
                )),
            ],
        );

        let encoded = serde_json::to_vec(&metadata).unwrap();
        let decoded: MediaMetadata = serde_json::from_slice(&encoded).unwrap();
        assert_eq!(decoded, metadata);
        assert!(!String::from_utf8(encoded).unwrap().contains("/Users/"));
    }

    #[test]
    fn media_metadata_serde_rejects_zero_dimensions_and_negative_duration() {
        let zero_dimensions = r#"{"format_names":[],"duration":null,"file_size_bytes":0,"streams":[{"kind":"video","metadata":{"index":0,"codec_name":null,"width":0,"height":1,"pixel_format":null,"average_frame_rate":null,"duration":null}}]}"#;
        assert!(serde_json::from_str::<MediaMetadata>(zero_dimensions).is_err());

        let negative_duration = r#"{"format_names":[],"duration":{"numerator":-1,"denominator":1},"file_size_bytes":0,"streams":[]}"#;
        assert!(serde_json::from_str::<MediaMetadata>(negative_duration).is_err());
    }

    #[test]
    fn media_metadata_serde_enforces_all_persisted_string_and_collection_bounds() {
        let metadata_with =
            |format_names, streams| MediaMetadata::from_probe(format_names, None, 0, streams);
        assert!(
            metadata_with(vec!["x".to_owned(); MAX_MEDIA_FORMAT_NAMES + 1], Vec::new(),)
                .validate()
                .is_err()
        );
        assert!(
            metadata_with(
                vec!["x".repeat(MAX_MEDIA_FORMAT_NAME_BYTES + 1)],
                Vec::new(),
            )
            .validate()
            .is_err()
        );
        assert!(
            metadata_with(
                Vec::new(),
                vec![MediaStreamMetadata::Other(OtherStreamMetadata::from_probe(
                    0,
                    None,
                    Some("x".repeat(MAX_MEDIA_CODEC_NAME_BYTES + 1)),
                ))],
            )
            .validate()
            .is_err()
        );
        assert!(
            metadata_with(
                Vec::new(),
                vec![MediaStreamMetadata::Other(OtherStreamMetadata::from_probe(
                    0,
                    Some("x".repeat(MAX_MEDIA_CODEC_TYPE_BYTES + 1)),
                    None,
                ))],
            )
            .validate()
            .is_err()
        );
        assert!(
            metadata_with(
                Vec::new(),
                vec![MediaStreamMetadata::Video(VideoStreamMetadata::from_probe(
                    0,
                    None,
                    NonZeroU32::new(1).unwrap(),
                    NonZeroU32::new(1).unwrap(),
                    Some("x".repeat(MAX_MEDIA_PIXEL_FORMAT_BYTES + 1)),
                    None,
                    None,
                ))],
            )
            .validate()
            .is_err()
        );
        assert!(
            metadata_with(
                Vec::new(),
                vec![MediaStreamMetadata::Audio(AudioStreamMetadata::from_probe(
                    0,
                    None,
                    None,
                    None,
                    Some("x".repeat(MAX_MEDIA_CHANNEL_LAYOUT_BYTES + 1)),
                    None,
                ))],
            )
            .validate()
            .is_err()
        );

        let stream = MediaStreamMetadata::Other(OtherStreamMetadata::from_probe(0, None, None));
        assert!(
            metadata_with(Vec::new(), vec![stream; MAX_MEDIA_STREAMS + 1])
                .validate()
                .is_err()
        );
        let invalid_wire = format!(
            r#"{{"format_names":["{}"],"duration":null,"file_size_bytes":0,"streams":[]}}"#,
            "x".repeat(MAX_MEDIA_FORMAT_NAME_BYTES + 1)
        );
        assert!(serde_json::from_str::<MediaMetadata>(&invalid_wire).is_err());
    }

    #[test]
    fn project_file_references_are_safe_relative_media_paths() {
        let source = MediaSourceRef::project_file("media/tone.wav").expect("valid path");
        assert_eq!(source.project_relative_path(), Some("media/tone.wav"));
        assert_eq!(source.uri(), "media/tone.wav");
        assert!(
            source.to_file_path().is_err(),
            "a relative path needs the project folder"
        );
        let root = std::env::temp_dir().join("or-project-file-reference");
        assert_eq!(
            source.resolve_path(&root),
            Some(root.join("media/tone.wav"))
        );

        for invalid in [
            "",
            "/media/tone.wav",
            "media/../tone.wav",
            "media/./tone.wav",
            "media\\tone.wav",
            "other/tone.wav",
            "media/",
            "media/a:b.wav",
            "media/CON.wav",
            "media/aux",
            "media/trailing.",
            "media/trailing ",
            "media/a*b.wav",
            "media/a?.wav",
            "media/a<b.wav",
            "media/a|b.wav",
        ] {
            assert!(
                MediaSourceRef::project_file(invalid).is_err(),
                "{invalid:?} must not be a project media path"
            );
        }
        // Case and Unicode NFD spellings stay byte-for-byte intact; validation
        // refuses illegal names without rewriting a project on Linux.
        for valid in [
            "media/Clip.MP4",
            "media/cafe\u{0301}.wav",
            "media/contrast.wav",
        ] {
            let source = MediaSourceRef::project_file(valid).expect("portable media path");
            assert_eq!(source.project_relative_path(), Some(valid));
        }
    }
}
