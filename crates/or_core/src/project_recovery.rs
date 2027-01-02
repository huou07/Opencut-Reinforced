use crate::project_storage::{atomic_replace_bytes, parent_directory};
use crate::{
    MAX_PROJECT_FILE_BYTES, ProjectCodecError, ProjectDocument, ProjectId, ProjectRevision,
    ProjectStorageError, decode_project, encode_project, load_project_file,
    save_project_file_atomic,
};
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use std::{
    error::Error,
    ffi::OsString,
    fmt,
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
};

const RECOVERY_FORMAT_MARKER: &str = "opencut-reinforced-recovery";
/// The schema the writer emits now.
///
/// Version 2 keeps the same envelope marker and the same recovery document, and
/// replaces the second full copy of the base document with its identity: project
/// id, base revision and a digest of the user content `same_user_content`
/// compares (`ProjectDocument::user_content_digest`). Version 1 stored the base
/// document in full beside the recovery document, so every 30 s autosave rewrote
/// two copies of the project (26.5 MB for a 13.3 MB project) and every
/// inspection decoded and re-encoded both. Version 1 sidecars still read, apply
/// and discard exactly as before.
pub const CURRENT_RECOVERY_SCHEMA_VERSION: u32 = 2;
/// The v2 slot (also `CURRENT_RECOVERY_SCHEMA_VERSION`): compact JSON, one
/// recovery document, digest base.
const RECOVERY_SCHEMA_VERSION_V2: u64 = 2;
/// Written before schema 2 (full base document + recovery document).
const RECOVERY_SCHEMA_VERSION_V1: u64 = 1;

/// The schema version 1 sidecars carry; still read, never written now.
const LEGACY_RECOVERY_SCHEMA_VERSION: u64 = RECOVERY_SCHEMA_VERSION_V1;

/// Maximum recovery sidecar size; an initial safety limit, not a target file size.
pub const MAX_RECOVERY_FILE_BYTES: u64 = 136 * 1024 * 1024;

/// One parsed recovery envelope, whichever schema version wrote it.
///
/// `deny_unknown_fields` keeps an unknown root key a refusal for both versions.
/// The two optional base shapes are checked against `schema_version` after
/// parsing so a version 1 file without `base_project` (or a version 2 file
/// without `base`) is still an `InvalidEnvelope`, and an unknown future version
/// still says `UnsupportedSchemaVersion`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RecoveryEnvelope<'a> {
    format: String,
    schema_version: u64,
    #[serde(borrow, default)]
    base_project: Option<&'a RawValue>,
    #[serde(borrow, default)]
    base: Option<&'a RawValue>,
    #[serde(borrow, default)]
    recovery_project: Option<&'a RawValue>,
}

/// The base a version 2 sidecar was derived from: identity, not content.
#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct RecoveryBaseV2 {
    project_id: ProjectId,
    revision: ProjectRevision,
    user_content_digest: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RecoveryMetadata {
    pub project_id: ProjectId,
    pub base_revision: ProjectRevision,
    pub recovery_revision: ProjectRevision,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RecoveryCandidate {
    metadata: RecoveryMetadata,
    recovery_project: ProjectDocument,
}

impl RecoveryCandidate {
    pub const fn metadata(&self) -> RecoveryMetadata {
        self.metadata
    }

    pub const fn recovery_project(&self) -> &ProjectDocument {
        &self.recovery_project
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RecoveryConflictReason {
    Orphaned,
    ForeignProject,
    ChangedLineage,
}

/// What inspecting a project for a recoverable autosave found.
///
/// `Candidate` carries the whole recovered document and is therefore four times the
/// size of any other arm. It stays unboxed on purpose: this value is RETURNED one at a
/// time and destructured by its caller — it is never stored in a collection, never
/// copied past the decision it exists for — so the extra bytes are one stack frame's
/// worth in one call, while boxing would add an allocation to the path that succeeds
/// (recovering a real file) to save nothing on the paths that do not.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RecoveryInspection {
    None,
    Candidate(RecoveryCandidate),
    Stale(RecoveryMetadata),
    Conflict {
        metadata: RecoveryMetadata,
        reason: RecoveryConflictReason,
    },
}

#[derive(Debug)]
pub enum RecoveryApplyOutcome {
    AppliedAndCleaned,
    AppliedCleanupPending { error: io::Error },
}

#[derive(Debug)]
pub enum ProjectRecoveryError {
    Io(io::Error),
    FileTooLarge { max_bytes: u64 },
    ProjectSnapshotTooLarge { max_bytes: u64 },
    InvalidUtf8,
    InvalidEnvelope,
    WrongFormatMarker,
    UnsupportedSchemaVersion(u64),
    InvalidBaseProject(ProjectCodecError),
    InvalidRecoveryProject(ProjectCodecError),
    ProjectIdMismatch,
    InvalidRevisionOrdering,
    DiskBaseMismatch,
    EncodingFailure,
    CheckpointWrite(ProjectStorageError),
    CanonicalProject(ProjectStorageError),
    NoCheckpoint,
    StaleCheckpoint,
    RecoveryConflict,
    ApplySave(ProjectStorageError),
}

impl fmt::Display for ProjectRecoveryError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "recovery sidecar I/O failed: {error}"),
            Self::FileTooLarge { max_bytes } => {
                write!(
                    formatter,
                    "recovery sidecar exceeds the {max_bytes}-byte limit"
                )
            }
            Self::ProjectSnapshotTooLarge { max_bytes } => write!(
                formatter,
                "project snapshot exceeds the {max_bytes}-byte project limit"
            ),
            Self::InvalidUtf8 => formatter.write_str("recovery sidecar is not valid UTF-8"),
            Self::InvalidEnvelope => formatter.write_str("recovery sidecar envelope is invalid"),
            Self::WrongFormatMarker => {
                formatter.write_str("recovery sidecar format marker is not supported")
            }
            Self::UnsupportedSchemaVersion(version) => {
                write!(
                    formatter,
                    "recovery schema version {version} is not supported"
                )
            }
            Self::InvalidBaseProject(error) => {
                write!(formatter, "recovery base project is invalid: {error}")
            }
            Self::InvalidRecoveryProject(error) => {
                write!(formatter, "recovery project is invalid: {error}")
            }
            Self::ProjectIdMismatch => {
                formatter.write_str("recovery base and project IDs do not match")
            }
            Self::InvalidRevisionOrdering => formatter.write_str(
                "recovery project revision must be newer than the base project revision",
            ),
            Self::DiskBaseMismatch => {
                formatter.write_str("canonical project does not match the recovery checkpoint base")
            }
            Self::EncodingFailure => formatter.write_str("recovery sidecar could not be encoded"),
            Self::CheckpointWrite(error) => {
                write!(formatter, "recovery checkpoint write failed: {error}")
            }
            Self::CanonicalProject(error) => {
                write!(formatter, "canonical project could not be loaded: {error}")
            }
            Self::NoCheckpoint => formatter.write_str("no recovery checkpoint is available"),
            Self::StaleCheckpoint => formatter.write_str("recovery checkpoint is stale"),
            Self::RecoveryConflict => {
                formatter.write_str("recovery checkpoint conflicts with the canonical project")
            }
            Self::ApplySave(error) => {
                write!(formatter, "recovered project could not be saved: {error}")
            }
        }
    }
}

impl Error for ProjectRecoveryError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::InvalidBaseProject(error) | Self::InvalidRecoveryProject(error) => Some(error),
            Self::CheckpointWrite(error)
            | Self::CanonicalProject(error)
            | Self::ApplySave(error) => Some(error),
            Self::FileTooLarge { .. }
            | Self::ProjectSnapshotTooLarge { .. }
            | Self::InvalidUtf8
            | Self::InvalidEnvelope
            | Self::WrongFormatMarker
            | Self::UnsupportedSchemaVersion(_)
            | Self::ProjectIdMismatch
            | Self::InvalidRevisionOrdering
            | Self::DiskBaseMismatch
            | Self::EncodingFailure
            | Self::NoCheckpoint
            | Self::StaleCheckpoint
            | Self::RecoveryConflict => None,
        }
    }
}

/// The base a checkpoint was derived from.
///
/// Version 1 stored the whole base document; version 2 stores only its identity
/// and a digest of the user content it holds.
enum CheckpointBase {
    Document(Box<ProjectDocument>),
    Identity { user_content_digest: String },
}

struct RecoveryCheckpoint {
    base: CheckpointBase,
    recovery_project: ProjectDocument,
    metadata: RecoveryMetadata,
}

impl RecoveryCheckpoint {
    /// Whether `canonical` holds the same user content as the base this
    /// checkpoint was written against.
    fn base_matches(&self, canonical: &ProjectDocument) -> bool {
        match &self.base {
            CheckpointBase::Document(base) => canonical.same_user_content(base),
            CheckpointBase::Identity {
                user_content_digest,
            } => canonical
                .user_content_digest()
                .is_ok_and(|digest| digest == *user_content_digest),
        }
    }
}

/// Writes a recovery snapshot only when the canonical file still equals its saved base.
pub fn write_recovery_checkpoint(
    project_path: &Path,
    base_project: &ProjectDocument,
    recovery_project: &ProjectDocument,
) -> Result<(), ProjectRecoveryError> {
    validate_pair(base_project, recovery_project)?;

    let disk_project =
        load_project_file(project_path).map_err(ProjectRecoveryError::CanonicalProject)?;
    if disk_project != *base_project {
        return Err(ProjectRecoveryError::DiskBaseMismatch);
    }

    let bytes = encode_checkpoint(base_project, recovery_project)?;
    write_checkpoint_bytes(project_path, &bytes).map_err(ProjectRecoveryError::CheckpointWrite)?;
    Ok(())
}

/// Writes a checkpoint against a canonical document the caller already loaded.
///
/// `autosave_checkpoint` inspects the recovery state first, which already read
/// and decoded the canonical file; this is the write half without a second
/// read+decode of a 13 MB document. The base comparison is the same exact
/// document equality `write_recovery_checkpoint` does.
pub(crate) fn write_recovery_checkpoint_against(
    project_path: &Path,
    disk_project: &ProjectDocument,
    base_project: &ProjectDocument,
    recovery_project: &ProjectDocument,
) -> Result<(), ProjectRecoveryError> {
    validate_pair(base_project, recovery_project)?;
    if *disk_project != *base_project {
        return Err(ProjectRecoveryError::DiskBaseMismatch);
    }
    let bytes = encode_checkpoint(base_project, recovery_project)?;
    write_checkpoint_bytes(project_path, &bytes).map_err(ProjectRecoveryError::CheckpointWrite)?;
    Ok(())
}

fn write_checkpoint_bytes(project_path: &Path, bytes: &[u8]) -> Result<(), ProjectStorageError> {
    let checkpoint_path = recovery_sidecar_path(project_path).map_err(|_| {
        ProjectStorageError::Io(io::Error::new(io::ErrorKind::InvalidInput, "project path"))
    })?;
    atomic_replace_bytes(&checkpoint_path, bytes)
}

/// Inspects a recovery sidecar without changing the canonical project or sidecar.
pub fn inspect_project_recovery(
    project_path: &Path,
) -> Result<RecoveryInspection, ProjectRecoveryError> {
    let checkpoint_path = recovery_sidecar_path(project_path)?;
    let Some(checkpoint) = read_checkpoint(&checkpoint_path)? else {
        return Ok(RecoveryInspection::None);
    };

    let canonical = match load_project_file(project_path) {
        Ok(project) => project,
        Err(ProjectStorageError::Io(error)) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(RecoveryInspection::Conflict {
                metadata: checkpoint.metadata,
                reason: RecoveryConflictReason::Orphaned,
            });
        }
        Err(error) => return Err(ProjectRecoveryError::CanonicalProject(error)),
    };
    Ok(inspect_checkpoint_against(&canonical, checkpoint))
}

/// Classifies the sidecar against a canonical document the caller already loaded.
///
/// `autosave_checkpoint` reads the canonical once and then needs both the
/// inspection and the write's base comparison; this is the inspection half
/// without a second read+decode of the canonical file.
pub(crate) fn inspect_recovery_against(
    canonical: &ProjectDocument,
    project_path: &Path,
) -> Result<RecoveryInspection, ProjectRecoveryError> {
    let checkpoint_path = recovery_sidecar_path(project_path)?;
    let Some(checkpoint) = read_checkpoint(&checkpoint_path)? else {
        return Ok(RecoveryInspection::None);
    };
    Ok(inspect_checkpoint_against(canonical, checkpoint))
}

/// Classifies a parsed checkpoint against a canonical document already loaded.
fn inspect_checkpoint_against(
    canonical: &ProjectDocument,
    checkpoint: RecoveryCheckpoint,
) -> RecoveryInspection {
    if canonical.id() != checkpoint.metadata.project_id {
        return RecoveryInspection::Conflict {
            metadata: checkpoint.metadata,
            reason: RecoveryConflictReason::ForeignProject,
        };
    }
    if canonical.same_user_content(&checkpoint.recovery_project)
        || canonical.revision() > checkpoint.metadata.recovery_revision
    {
        return RecoveryInspection::Stale(checkpoint.metadata);
    }
    if checkpoint.base_matches(canonical) {
        return RecoveryInspection::Candidate(RecoveryCandidate {
            metadata: checkpoint.metadata,
            recovery_project: checkpoint.recovery_project,
        });
    }

    RecoveryInspection::Conflict {
        metadata: checkpoint.metadata,
        reason: RecoveryConflictReason::ChangedLineage,
    }
}

/// Explicitly applies a freshly revalidated recovery candidate to the canonical file.
pub fn apply_project_recovery(
    project_path: &Path,
) -> Result<RecoveryApplyOutcome, ProjectRecoveryError> {
    apply_project_recovery_with(
        project_path,
        |path, project| save_project_file_atomic(path, project),
        |path| fs::remove_file(path),
    )
}

fn apply_project_recovery_with(
    project_path: &Path,
    save: impl FnOnce(&Path, &ProjectDocument) -> Result<(), ProjectStorageError>,
    remove: impl FnOnce(&Path) -> io::Result<()>,
) -> Result<RecoveryApplyOutcome, ProjectRecoveryError> {
    let recovery_project = match inspect_project_recovery(project_path)? {
        RecoveryInspection::None => return Err(ProjectRecoveryError::NoCheckpoint),
        RecoveryInspection::Candidate(candidate) => candidate.recovery_project,
        RecoveryInspection::Stale(_) => return Err(ProjectRecoveryError::StaleCheckpoint),
        RecoveryInspection::Conflict { .. } => return Err(ProjectRecoveryError::RecoveryConflict),
    };

    save(project_path, &recovery_project).map_err(ProjectRecoveryError::ApplySave)?;
    let checkpoint_path = recovery_sidecar_path(project_path)?;
    match remove(&checkpoint_path) {
        Ok(()) => Ok(RecoveryApplyOutcome::AppliedAndCleaned),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            Ok(RecoveryApplyOutcome::AppliedAndCleaned)
        }
        Err(error) => Ok(RecoveryApplyOutcome::AppliedCleanupPending { error }),
    }
}

/// Explicitly removes a recovery sidecar without decoding it or changing the project.
pub fn discard_project_recovery(project_path: &Path) -> Result<bool, ProjectRecoveryError> {
    let checkpoint_path = recovery_sidecar_path(project_path)?;
    match fs::remove_file(checkpoint_path) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(ProjectRecoveryError::Io(error)),
    }
}

fn validate_pair(
    base_project: &ProjectDocument,
    recovery_project: &ProjectDocument,
) -> Result<(), ProjectRecoveryError> {
    if base_project.id() != recovery_project.id() {
        return Err(ProjectRecoveryError::ProjectIdMismatch);
    }
    if recovery_project.revision() <= base_project.revision() {
        return Err(ProjectRecoveryError::InvalidRevisionOrdering);
    }
    Ok(())
}

fn encode_checkpoint(
    base_project: &ProjectDocument,
    recovery_project: &ProjectDocument,
) -> Result<Vec<u8>, ProjectRecoveryError> {
    let base = RecoveryBaseV2 {
        project_id: base_project.id(),
        revision: base_project.revision(),
        user_content_digest: base_project
            .user_content_digest()
            .map_err(ProjectRecoveryError::InvalidBaseProject)?,
    };
    // One copy of the recovery document, written as compact JSON (the schema-2
    // envelope): the checkpoint is a recovery sidecar, not a file a person
    // reads, and indentation only made it larger and slower to write.
    let recovery_value = encode_project_value(recovery_project, false)?;
    let envelope = serde_json::json!({
        "format": RECOVERY_FORMAT_MARKER,
        "schema_version": RECOVERY_SCHEMA_VERSION_V2,
        "base": base,
        "recovery_project": recovery_value,
    });
    let mut bytes =
        serde_json::to_vec(&envelope).map_err(|_| ProjectRecoveryError::EncodingFailure)?;
    bytes.push(b'\n');
    if bytes.len() as u64 > MAX_RECOVERY_FILE_BYTES {
        return Err(ProjectRecoveryError::FileTooLarge {
            max_bytes: MAX_RECOVERY_FILE_BYTES,
        });
    }
    Ok(bytes)
}

fn encode_project_value(
    project: &ProjectDocument,
    is_base: bool,
) -> Result<Box<RawValue>, ProjectRecoveryError> {
    let encoded = encode_project(project).map_err(|error| {
        if is_base {
            ProjectRecoveryError::InvalidBaseProject(error)
        } else {
            ProjectRecoveryError::InvalidRecoveryProject(error)
        }
    })?;
    if encoded.len() as u64 > MAX_PROJECT_FILE_BYTES {
        return Err(ProjectRecoveryError::ProjectSnapshotTooLarge {
            max_bytes: MAX_PROJECT_FILE_BYTES,
        });
    }
    RawValue::from_string(encoded).map_err(|_| ProjectRecoveryError::EncodingFailure)
}

fn read_checkpoint(path: &Path) -> Result<Option<RecoveryCheckpoint>, ProjectRecoveryError> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(ProjectRecoveryError::Io(error)),
    };
    if file.metadata().map_err(ProjectRecoveryError::Io)?.len() > MAX_RECOVERY_FILE_BYTES {
        return Err(ProjectRecoveryError::FileTooLarge {
            max_bytes: MAX_RECOVERY_FILE_BYTES,
        });
    }

    let mut bytes = Vec::new();
    file.take(MAX_RECOVERY_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(ProjectRecoveryError::Io)?;
    if bytes.len() as u64 > MAX_RECOVERY_FILE_BYTES {
        return Err(ProjectRecoveryError::FileTooLarge {
            max_bytes: MAX_RECOVERY_FILE_BYTES,
        });
    }
    let encoded = std::str::from_utf8(&bytes).map_err(|_| ProjectRecoveryError::InvalidUtf8)?;
    let envelope: RecoveryEnvelope<'_> =
        serde_json::from_str(encoded).map_err(|_| ProjectRecoveryError::InvalidEnvelope)?;
    if envelope.format != RECOVERY_FORMAT_MARKER {
        return Err(ProjectRecoveryError::WrongFormatMarker);
    }
    match envelope.schema_version {
        LEGACY_RECOVERY_SCHEMA_VERSION => {
            let (Some(base_project), Some(recovery_project)) =
                (envelope.base_project, envelope.recovery_project)
            else {
                return Err(ProjectRecoveryError::InvalidEnvelope);
            };
            if envelope.base.is_some() {
                return Err(ProjectRecoveryError::InvalidEnvelope);
            }
            let base_project = decode_project_value(base_project, true)?;
            let recovery_project = decode_project_value(recovery_project, false)?;
            validate_pair(&base_project, &recovery_project)?;
            let metadata = RecoveryMetadata {
                project_id: base_project.id(),
                base_revision: base_project.revision(),
                recovery_revision: recovery_project.revision(),
            };
            Ok(Some(RecoveryCheckpoint {
                base: CheckpointBase::Document(Box::new(base_project)),
                recovery_project,
                metadata,
            }))
        }
        RECOVERY_SCHEMA_VERSION_V2 => {
            let (Some(base), Some(recovery_project)) = (envelope.base, envelope.recovery_project)
            else {
                return Err(ProjectRecoveryError::InvalidEnvelope);
            };
            if envelope.base_project.is_some() {
                return Err(ProjectRecoveryError::InvalidEnvelope);
            }
            let base: RecoveryBaseV2 = serde_json::from_str(base.get())
                .map_err(|_| ProjectRecoveryError::InvalidEnvelope)?;
            if base.user_content_digest.len() != 64
                || !base
                    .user_content_digest
                    .bytes()
                    .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
            {
                return Err(ProjectRecoveryError::InvalidEnvelope);
            }
            let recovery_project = decode_project_value(recovery_project, false)?;
            if base.project_id != recovery_project.id() {
                return Err(ProjectRecoveryError::ProjectIdMismatch);
            }
            if recovery_project.revision() <= base.revision {
                return Err(ProjectRecoveryError::InvalidRevisionOrdering);
            }
            let metadata = RecoveryMetadata {
                project_id: base.project_id,
                base_revision: base.revision,
                recovery_revision: recovery_project.revision(),
            };
            Ok(Some(RecoveryCheckpoint {
                base: CheckpointBase::Identity {
                    user_content_digest: base.user_content_digest,
                },
                recovery_project,
                metadata,
            }))
        }
        version => Err(ProjectRecoveryError::UnsupportedSchemaVersion(version)),
    }
}

fn decode_project_value(
    value: &RawValue,
    is_base: bool,
) -> Result<ProjectDocument, ProjectRecoveryError> {
    let project = decode_project(value.get()).map_err(|error| {
        if is_base {
            ProjectRecoveryError::InvalidBaseProject(error)
        } else {
            ProjectRecoveryError::InvalidRecoveryProject(error)
        }
    })?;
    // The encoder's invariants, without serialising a 13 MB string only to
    // measure it: `validate_project_for_encode` is exactly what `encode_project`
    // checks before it writes, and the raw value's length is what the file
    // itself carries (the encoder writes pretty JSON, as this value is).
    crate::project_document::validate_project_for_encode(&project).map_err(|error| {
        if is_base {
            ProjectRecoveryError::InvalidBaseProject(error)
        } else {
            ProjectRecoveryError::InvalidRecoveryProject(error)
        }
    })?;
    if value.get().len() as u64 > MAX_PROJECT_FILE_BYTES {
        return Err(ProjectRecoveryError::ProjectSnapshotTooLarge {
            max_bytes: MAX_PROJECT_FILE_BYTES,
        });
    }
    Ok(project)
}

/// The sidecar a project's recovery checkpoint lives in.
///
/// Exposed so a caller can notice that the checkpoint it may supersede is still
/// the same file it read, instead of deleting whatever happens to be there.
pub fn recovery_sidecar_path(project_path: &Path) -> Result<PathBuf, ProjectRecoveryError> {
    let target_name = project_path.file_name().ok_or_else(|| {
        ProjectRecoveryError::Io(io::Error::new(
            io::ErrorKind::InvalidInput,
            "project path must name a file",
        ))
    })?;
    let mut sidecar_name = OsString::from(".");
    sidecar_name.push(target_name);
    sidecar_name.push(".or-recovery");
    Ok(parent_directory(project_path).join(sidecar_name))
}

#[cfg(test)]
mod tests {
    use super::{
        RecoveryApplyOutcome, apply_project_recovery_with, discard_project_recovery,
        inspect_project_recovery, write_recovery_checkpoint,
    };
    use crate::{
        ProjectDocument, ProjectStorageError, load_project_file, save_project_file_atomic,
    };
    use serde_json::json;
    use std::{fs, io, path::PathBuf};
    use uuid::Uuid;

    struct TestDirectory(PathBuf);

    impl TestDirectory {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!("or-recovery-unit-{}", Uuid::new_v4()));
            fs::create_dir(&path).unwrap();
            Self(path)
        }

        fn project_path(&self) -> PathBuf {
            self.0.join("example.orproj")
        }
    }

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn next_project(base: &ProjectDocument) -> ProjectDocument {
        let mut wire: serde_json::Value =
            serde_json::from_str(&crate::encode_project(base).unwrap()).unwrap();
        wire["project"]["revision"] = json!(base.revision().value() + 1);
        wire["project"]["name"] = json!("Recovered");
        crate::decode_project(&serde_json::to_string(&wire).unwrap()).unwrap()
    }

    #[test]
    fn apply_save_failure_preserves_the_canonical_file_and_checkpoint() {
        let directory = TestDirectory::new();
        let path = directory.project_path();
        let base = ProjectDocument::new("Base");
        let recovery = next_project(&base);
        save_project_file_atomic(&path, &base).unwrap();
        write_recovery_checkpoint(&path, &base, &recovery).unwrap();

        let result = apply_project_recovery_with(
            &path,
            |_, _| {
                Err(ProjectStorageError::Io(io::Error::other(
                    "injected save failure",
                )))
            },
            |path| fs::remove_file(path),
        );

        assert!(result.is_err());
        assert_eq!(load_project_file(&path).unwrap(), base);
        assert!(matches!(
            inspect_project_recovery(&path).unwrap(),
            crate::RecoveryInspection::Candidate(_)
        ));
    }

    #[test]
    fn cleanup_failure_reports_applied_state_and_leaves_a_stale_checkpoint() {
        let directory = TestDirectory::new();
        let path = directory.project_path();
        let base = ProjectDocument::new("Base");
        let recovery = next_project(&base);
        save_project_file_atomic(&path, &base).unwrap();
        write_recovery_checkpoint(&path, &base, &recovery).unwrap();

        let outcome = apply_project_recovery_with(
            &path,
            |project_path, project| save_project_file_atomic(project_path, project),
            |_| Err(io::Error::other("injected cleanup failure")),
        )
        .unwrap();

        assert!(matches!(
            outcome,
            RecoveryApplyOutcome::AppliedCleanupPending { .. }
        ));
        assert_eq!(load_project_file(&path).unwrap(), recovery);
        assert!(matches!(
            inspect_project_recovery(&path).unwrap(),
            crate::RecoveryInspection::Stale(_)
        ));
        assert!(discard_project_recovery(&path).unwrap());
    }
}
