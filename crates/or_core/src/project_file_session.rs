use crate::project_storage::create_project_file_new;
use crate::project_storage::{DESTINATION_OUTLAST, DESTINATION_OUTLAST_BACKOFF};
use crate::{
    ApplicationRequest, ApplicationResponse, CommandEnvelope, CommandResult, MediaCredit, MediaId,
    MediaImportError, MediaItem, MediaMetadataValidationError, OperationError, OperationErrorCode,
    ProjectDocument, ProjectSession, ProjectStorageError, RecoveryInspection,
    discard_project_recovery, inspect_project_recovery, load_project_file, prepare_media_import,
    save_project_file_atomic, write_recovery_checkpoint,
};
use serde::{Deserialize, Serialize};
use std::{
    error::Error,
    fmt,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

/// Stable failure categories for file-backed project session operations.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ProjectFileSessionErrorCode {
    RecoveryRequired,
    ProjectFileChanged,
    /// A dirty document whose save is blocked cannot be discarded until a salvage
    /// copy of the live edits exists.
    SalvageRequired,
    DestinationExists,
    /// The destination was held open by another program for the whole retry
    /// window. Distinct from `StorageFailure` because the user can fix it.
    DestinationBusy,
    StorageFailure,
}

/// A safe error from opening or saving a file-backed project session.
#[derive(Debug)]
pub struct ProjectFileSessionError {
    code: ProjectFileSessionErrorCode,
    detail: String,
    /// On `PROJECT_FILE_CHANGED`: the revision the canonical file holds on disk.
    disk_revision: Option<u64>,
    /// On `PROJECT_FILE_CHANGED`: the revision this session opened (its saved base).
    base_revision: Option<u64>,
}

impl ProjectFileSessionError {
    /// The canonical file changed under this session: carries both revisions so
    /// a caller can show what it would overwrite (disk) against what it holds.
    fn changed(disk_revision: Option<u64>, base_revision: Option<u64>) -> Self {
        let detail = match (disk_revision, base_revision) {
            (Some(disk), Some(base)) => format!(
                "the project file no longer matches this session's saved base \
                 (disk revision {disk}, saved base revision {base}); \
                 resolve with `project resolve-save --take-live` or `--take-disk`"
            ),
            _ => "the project file no longer matches this session's saved base".to_owned(),
        };
        Self {
            code: ProjectFileSessionErrorCode::ProjectFileChanged,
            detail,
            disk_revision,
            base_revision,
        }
    }

    pub const fn code(&self) -> ProjectFileSessionErrorCode {
        self.code
    }

    /// The disk revision that conflicted with the saved base, when known.
    pub const fn disk_revision(&self) -> Option<u64> {
        self.disk_revision
    }

    /// The session's saved-base revision, when known.
    pub const fn base_revision(&self) -> Option<u64> {
        self.base_revision
    }
}

impl fmt::Display for ProjectFileSessionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: {}", self.code.as_str(), self.detail)
    }
}

impl Error for ProjectFileSessionError {}

/// Failure while preparing or dispatching a file-backed media import.
#[derive(Debug)]
pub enum ProjectFileMediaImportError {
    Preparation(MediaImportError),
    Operation(OperationError),
}

impl fmt::Display for ProjectFileMediaImportError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Preparation(error) => write!(formatter, "{error}"),
            Self::Operation(error) => write!(formatter, "{error}"),
        }
    }
}

impl Error for ProjectFileMediaImportError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Preparation(error) => Some(error),
            Self::Operation(error) => Some(error),
        }
    }
}

#[derive(Debug)]
pub enum ProjectFileMediaRelinkError {
    Preparation(MediaImportError),
    Operation(OperationError),
}

impl fmt::Display for ProjectFileMediaRelinkError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Preparation(error) => write!(formatter, "{error}"),
            Self::Operation(error) => write!(formatter, "{error}"),
        }
    }
}

impl Error for ProjectFileMediaRelinkError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Preparation(error) => Some(error),
            Self::Operation(error) => Some(error),
        }
    }
}

impl ProjectFileSessionErrorCode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::RecoveryRequired => "RECOVERY_REQUIRED",
            Self::ProjectFileChanged => "PROJECT_FILE_CHANGED",
            Self::SalvageRequired => "SALVAGE_REQUIRED",
            Self::DestinationExists => "DESTINATION_EXISTS",
            Self::DestinationBusy => "DESTINATION_BUSY",
            Self::StorageFailure => "STORAGE_FAILURE",
        }
    }
}

/// One loaded project file, its live runtime session, and the exact saved base.
#[derive(Debug, Eq, PartialEq)]
pub struct ProjectFileSession {
    project_path: PathBuf,
    last_saved_project: ProjectDocument,
    last_autosaved_project: Option<ProjectDocument>,
    /// The salvage copy autosave wrote when the base had moved (`recovered-r<rev>`).
    last_salvage_copy: Option<PathBuf>,
    session: ProjectSession,
}

impl ProjectFileSession {
    /// Creates a new file-backed project without replacing an existing destination.
    pub fn create_new(
        path: impl AsRef<Path>,
        name: impl Into<String>,
    ) -> Result<Self, ProjectFileSessionError> {
        let project_path = path.as_ref().to_path_buf();
        check_recovery(&project_path)?;
        let mut project = ProjectDocument::new(name);
        let _ = crate::portable::sync_portable_data(&mut project, &project_path);
        create_project_file_new(&project_path, &project).map_err(storage_error)?;

        Ok(Self {
            project_path,
            last_saved_project: project.clone(),
            last_autosaved_project: None,
            last_salvage_copy: None,
            session: ProjectSession::open(project),
        })
    }

    /// Loads a project without applying or discarding any recovery checkpoint.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, ProjectFileSessionError> {
        let project_path = path.as_ref().to_path_buf();
        let disk_project = load_project_file(&project_path).map_err(storage_error)?;
        check_recovery(&project_path)?;
        // A project copied to another machine carries its models inside the
        // authoring bundle; restore missing model/dependency files so the
        // renderer can resolve the scene's relative model paths immediately.
        let _ = crate::portable::restore_portable_models(&disk_project, &project_path);
        let mut live_project = disk_project.clone();
        // An old project that has no context yet gets one on open, and a project
        // whose local source files are available gets a fresh bundle. A sync
        // failure never makes an otherwise readable project unopenable.
        let _ = crate::portable::sync_portable_data(&mut live_project, &project_path);

        Ok(Self {
            project_path,
            last_saved_project: disk_project,
            last_autosaved_project: None,
            last_salvage_copy: None,
            session: ProjectSession::open(live_project),
        })
    }

    pub fn project_path(&self) -> &Path {
        &self.project_path
    }

    /// The salvage copy the last autosave wrote when the base had moved.
    pub fn last_salvage_copy(&self) -> Option<&Path> {
        self.last_salvage_copy.as_deref()
    }

    pub const fn session(&self) -> &ProjectSession {
        &self.session
    }

    /// Whether the live document holds anything the saved file does not.
    ///
    /// The revision is bookkeeping and deliberately not part of this question:
    /// every command and every undo bumps it, so comparing whole documents would
    /// report a project whose content is exactly the file's as unsaved forever
    /// after the first edit. Undoing back to the saved picture is the common
    /// case, and it leaves the person with a probe they must discard and a close
    /// prompt about changes that do not exist.
    pub fn is_dirty(&self) -> bool {
        !holds_same_content(self.session.project(), &self.last_saved_project)
    }

    /// Writes a recovery sidecar for dirty in-memory state without touching the canonical file.
    /// Returns whether a checkpoint was written.
    /// Writes the live document to `destination`, leaving the project file untouched.
    ///
    /// The door a session needs when it holds edits it must not SAVE. `autosave_checkpoint`
    /// deliberately refuses when the project file no longer matches the base this session opened
    /// — a checkpoint applied over somebody else's save would overwrite it — so a session that
    /// lost that race had a dirty document, a save it could not perform, and nowhere to put the
    /// work; closing it lost the edits.
    ///
    /// A COPY rather than a checkpoint because a copy is what a person can act on: open it, diff
    /// it, or keep it. Nothing is invented about lineage, and the destination is the caller's.
    pub fn salvage_to(&self, destination: &Path) -> Result<(), ProjectFileSessionError> {
        save_project_file_atomic(destination, self.session.project()).map_err(storage_error)
    }

    pub fn autosave_checkpoint(&mut self) -> Result<bool, ProjectFileSessionError> {
        let current_project = self.session.project().clone();
        let inspection = inspect_project_recovery(&self.project_path)
            .map_err(|error| recovery_error(&error.to_string()))?;

        if holds_same_content(&current_project, &self.last_saved_project) {
            if let (Some(autosaved), RecoveryInspection::Candidate(candidate)) =
                (&self.last_autosaved_project, &inspection)
                && candidate.recovery_project() == autosaved
            {
                discard_project_recovery(&self.project_path)
                    .map_err(|error| recovery_error(&error.to_string()))?;
            }
            self.last_autosaved_project = None;
            return Ok(false);
        }

        match inspection {
            RecoveryInspection::None | RecoveryInspection::Stale(_) => {}
            RecoveryInspection::Candidate(candidate)
                if candidate.recovery_project() == &current_project
                    || self.last_autosaved_project.as_ref()
                        == Some(candidate.recovery_project()) => {}
            RecoveryInspection::Candidate(_) | RecoveryInspection::Conflict { .. } => {
                return Err(recovery_error(
                    "an unrelated recovery checkpoint needs explicit attention",
                ));
            }
        }

        match write_recovery_checkpoint(
            &self.project_path,
            &self.last_saved_project,
            &current_project,
        ) {
            Ok(()) => {
                self.last_autosaved_project = Some(current_project);
                Ok(true)
            }
            // The base moved under us (another owner saved). A checkpoint cannot
            // be applied over somebody else's save, but the unsaved work must not
            // vanish: write it beside the canonical file as a salvage copy instead.
            // Recovery never depends on the save base.
            Err(crate::ProjectRecoveryError::DiskBaseMismatch) => {
                let stamp = utc_stamp();
                let salvage = sibling_copy_path(
                    &self.project_path,
                    &format!("recovered-r{}", current_project.revision().value()),
                    &stamp,
                );
                save_project_file_atomic(&salvage, &current_project).map_err(storage_error)?;
                self.last_salvage_copy = Some(salvage);
                Ok(true)
            }
            Err(error) => Err(recovery_error(&error.to_string())),
        }
    }

    /// Removes this session's recovery snapshot when the user explicitly discards its edits.
    /// An unrelated or conflicting checkpoint is never removed.
    ///
    /// A failed save followed by Discard must never destroy the only recoverable
    /// version: when the document is dirty and the canonical file no longer equals
    /// this session's saved base (so `save` would be refused), the discard is
    /// refused with `SALVAGE_REQUIRED` unless a salvage copy of the live document
    /// was already written for this state.
    pub fn discard_unsaved_recovery_checkpoint(&mut self) -> Result<bool, ProjectFileSessionError> {
        if self.is_dirty()
            && self
                .last_salvage_copy
                .as_ref()
                .is_none_or(|path| !path.exists())
        {
            let disk = load_project_file(&self.project_path).map_err(storage_error)?;
            if disk != self.last_saved_project {
                return Err(ProjectFileSessionError {
                    code: ProjectFileSessionErrorCode::SalvageRequired,
                    detail: "unsaved edits cannot be saved (the project file changed); \
                             write a salvage copy first"
                        .to_owned(),
                    disk_revision: Some(disk.revision().value()),
                    base_revision: Some(self.last_saved_project.revision().value()),
                });
            }
        }
        let discarded = if let Some(autosaved) = &self.last_autosaved_project
            && let RecoveryInspection::Candidate(candidate) =
                inspect_project_recovery(&self.project_path)
                    .map_err(|error| recovery_error(&error.to_string()))?
            && candidate.recovery_project() == autosaved
        {
            discard_project_recovery(&self.project_path)
                .map_err(|error| recovery_error(&error.to_string()))?;
            true
        } else {
            false
        };
        self.last_autosaved_project = None;
        Ok(discarded)
    }

    /// Dispatches through the same command, query, and transaction paths as ProjectSession.
    pub fn handle_application_request(
        &mut self,
        request: ApplicationRequest,
    ) -> ApplicationResponse {
        let request = match self.prepare_project_media_request(request) {
            Ok(request) => request,
            Err(_) => {
                return ApplicationResponse::Error(OperationError::new(
                    OperationErrorCode::MediaStorageFailure,
                ));
            }
        };
        let is_summary = matches!(
            &request,
            ApplicationRequest::Query(envelope) if envelope.query_id == "project.summary"
        );
        let response = self.session.handle_application_request(request);
        if is_summary && let ApplicationResponse::Query(mut result) = response {
            let status = self.status_snapshot();
            result.saved_revision = Some(status.saved_revision);
            result.disk_revision = status.disk_revision;
            result.recovery_status = Some(status.recovery_status);
            result.salvage_available = Some(status.salvage_available);
            return ApplicationResponse::Query(result);
        }
        response
    }

    fn prepare_project_media_request(
        &self,
        request: ApplicationRequest,
    ) -> Result<ApplicationRequest, MediaImportError> {
        let mut command = match request {
            ApplicationRequest::Command(command) => command,
            other => return Ok(other),
        };
        if !matches!(command.command_id.as_str(), "media.add" | "media.relink") {
            return Ok(ApplicationRequest::Command(command));
        }
        let Some(item_value) = command.arguments.get("item").cloned() else {
            return Ok(ApplicationRequest::Command(command));
        };
        let Ok(item) = serde_json::from_value::<MediaItem>(item_value) else {
            return Ok(ApplicationRequest::Command(command));
        };
        let project_dir = self.project_path.parent().unwrap_or_else(|| Path::new("."));
        let stored = crate::media_import::store_audio_in_project(&item, project_dir)?;
        if stored != item {
            command.arguments["item"] = serde_json::to_value(&stored).map_err(|_| {
                MediaImportError::InvalidMetadata(MediaMetadataValidationError::Invalid)
            })?;
        }
        Ok(ApplicationRequest::Command(command))
    }

    /// Prepares an external source, then adds it through the normal command path.
    pub fn import_media(
        &mut self,
        path: impl AsRef<Path>,
    ) -> Result<(MediaItem, CommandResult), ProjectFileMediaImportError> {
        self.import_media_recording(path, None)
    }

    /// Imports one file, recording the catalogue asset its bytes are.
    ///
    /// The asset id is not decoration: it is what lets `or assets credits` answer
    /// from the project instead of from a command line, and what lets a licence
    /// corrected in a later build reach a project that already used the asset.
    /// An id this build does not ship is refused before the command runs, so a
    /// project cannot record a credit nobody can look up.
    pub fn import_media_recording(
        &mut self,
        path: impl AsRef<Path>,
        asset_id: Option<&str>,
    ) -> Result<(MediaItem, CommandResult), ProjectFileMediaImportError> {
        self.import_media_recording_with_credit(path, asset_id, None)
    }

    /// The same import, recording non-catalogue credit fields on the item.
    pub fn import_media_recording_with_credit(
        &mut self,
        path: impl AsRef<Path>,
        asset_id: Option<&str>,
        credit: Option<MediaCredit>,
    ) -> Result<(MediaItem, CommandResult), ProjectFileMediaImportError> {
        let project_id = self.session.project_id();
        let project_instance_id = self.session.project_instance_id();
        let expected_revision = self.session.project_revision();
        let prepared = prepare_media_import(path.as_ref())
            .map_err(ProjectFileMediaImportError::Preparation)?;
        let mut item = match asset_id {
            Some(asset_id) => prepared.with_asset_id(asset_id).map_err(|error| {
                ProjectFileMediaImportError::Preparation(MediaImportError::UnusableAsset(error))
            })?,
            None => prepared,
        };
        if let Some(credit) = credit {
            item = item.with_credit(Some(credit)).map_err(|error| {
                ProjectFileMediaImportError::Preparation(MediaImportError::InvalidMetadata(error))
            })?;
        }
        let project_dir = self.project_path.parent().unwrap_or_else(|| Path::new("."));
        // Audio becomes project-owned bytes inside `media/`; the source is then
        // relative on save and packaged by the authoring bundle.
        let item = crate::media_import::store_audio_in_project(&item, project_dir)
            .map_err(ProjectFileMediaImportError::Preparation)?;
        let command = CommandEnvelope::add_media(
            project_id,
            project_instance_id,
            expected_revision,
            item.clone(),
        );
        let result = self
            .session
            .execute_command(command)
            .map_err(ProjectFileMediaImportError::Operation)?;
        Ok((item, result))
    }

    /// Points an existing media item at a different file.
    ///
    /// `asset_id` restates which catalogue entry the new bytes are. Absent means the
    /// caller says nothing, and the command keeps the credit the project already
    /// recorded — a move is not a claim that the file stopped being the same asset.
    pub fn relink_media(
        &mut self,
        media_id: MediaId,
        path: impl AsRef<Path>,
    ) -> Result<(MediaItem, CommandResult), ProjectFileMediaRelinkError> {
        self.relink_media_recording(media_id, path, None)
    }

    /// The same, stating the catalogue asset the new file is.
    pub fn relink_media_recording(
        &mut self,
        media_id: MediaId,
        path: impl AsRef<Path>,
        asset_id: Option<&str>,
    ) -> Result<(MediaItem, CommandResult), ProjectFileMediaRelinkError> {
        self.relink_media_recording_with_credit(media_id, path, asset_id, None)
    }

    /// The same relink, restating credit when the caller supplies it.
    pub fn relink_media_recording_with_credit(
        &mut self,
        media_id: MediaId,
        path: impl AsRef<Path>,
        asset_id: Option<&str>,
        credit: Option<MediaCredit>,
    ) -> Result<(MediaItem, CommandResult), ProjectFileMediaRelinkError> {
        if !self
            .session
            .project()
            .media_items()
            .iter()
            .any(|item| item.id() == media_id)
        {
            return Err(ProjectFileMediaRelinkError::Operation(OperationError::new(
                OperationErrorCode::MediaNotFound,
            )));
        }
        let project_id = self.session.project_id();
        let project_instance_id = self.session.project_instance_id();
        let expected_revision = self.session.project_revision();
        let prepared = prepare_media_import(path.as_ref())
            .map_err(ProjectFileMediaRelinkError::Preparation)?;
        let item = MediaItem::new(
            media_id,
            prepared.source().clone(),
            prepared.metadata().clone(),
        )
        .map_err(|_: MediaMetadataValidationError| {
            ProjectFileMediaRelinkError::Operation(OperationError::new(
                OperationErrorCode::InvalidArguments,
            ))
        })?;
        let mut item = match asset_id {
            Some(asset_id) => item.with_asset_id(asset_id).map_err(|error| {
                ProjectFileMediaRelinkError::Preparation(MediaImportError::UnusableAsset(error))
            })?,
            None => item,
        };
        if let Some(credit) = credit {
            item = item.with_credit(Some(credit)).map_err(|error| {
                ProjectFileMediaRelinkError::Preparation(MediaImportError::InvalidMetadata(error))
            })?;
        }
        let project_dir = self.project_path.parent().unwrap_or_else(|| Path::new("."));
        let item = crate::media_import::store_audio_in_project(&item, project_dir)
            .map_err(ProjectFileMediaRelinkError::Preparation)?;
        let result = self
            .session
            .execute_command(CommandEnvelope::relink_media(
                project_id,
                project_instance_id,
                expected_revision,
                item.clone(),
            ))
            .map_err(ProjectFileMediaRelinkError::Operation)?;
        Ok((item, result))
    }

    /// Saves only if recovery state is safe and the canonical file still equals the saved base.
    pub fn save(&mut self) -> Result<(), ProjectFileSessionError> {
        let current_disk = load_project_file(&self.project_path).map_err(storage_error)?;
        if current_disk != self.last_saved_project {
            return Err(ProjectFileSessionError::changed(
                Some(current_disk.revision().value()),
                Some(self.last_saved_project.revision().value()),
            ));
        }

        if let Err(error) = self.session.sync_portable_for_storage(&self.project_path) {
            return Err(ProjectFileSessionError {
                code: ProjectFileSessionErrorCode::StorageFailure,
                detail: error.to_string(),
                disk_revision: None,
                base_revision: None,
            });
        }
        let current_project = self.session.project().clone();
        match inspect_project_recovery(&self.project_path)
            .map_err(|error| recovery_error(&error.to_string()))?
        {
            RecoveryInspection::None | RecoveryInspection::Stale(_) => {}
            RecoveryInspection::Candidate(candidate)
                if candidate.recovery_project() == &current_project
                    || self.last_autosaved_project.as_ref()
                        == Some(candidate.recovery_project()) => {}
            RecoveryInspection::Candidate(_) | RecoveryInspection::Conflict { .. } => {
                return Err(recovery_error(
                    "a recovery checkpoint needs explicit attention",
                ));
            }
        }
        self.write_canonical(&current_project)?;
        self.last_saved_project = current_project.clone();
        if let Some(autosaved) = self.last_autosaved_project.take() {
            self.discard_superseded_checkpoint(&autosaved);
        }
        Ok(())
    }

    /// The revision the canonical file holds right now (for a conflict report).
    pub fn disk_revision(&self) -> Result<u64, ProjectFileSessionError> {
        load_project_file(&self.project_path)
            .map(|document| document.revision().value())
            .map_err(storage_error)
    }

    /// Small status snapshot for the summary: disk revision, whether a recovery
    /// candidate or salvage copy exists, and the saved-base revision.
    pub fn status_snapshot(&self) -> ProjectStatusSnapshot {
        let disk_revision = self.disk_revision().ok();
        let recovery_status = match inspect_project_recovery(&self.project_path) {
            Ok(RecoveryInspection::Candidate(_)) => "candidate",
            Ok(RecoveryInspection::Conflict { .. }) => "conflict",
            Ok(RecoveryInspection::Stale(_) | RecoveryInspection::None) | Err(_) => "none",
        };
        let salvage_available = self
            .last_salvage_copy
            .as_ref()
            .is_some_and(|path| path.exists());
        ProjectStatusSnapshot {
            saved_revision: self.last_saved_project.revision().value(),
            disk_revision,
            recovery_status: recovery_status.to_owned(),
            salvage_available,
        }
    }

    /// Resolves a `PROJECT_FILE_CHANGED` conflict by keeping the live document.
    ///
    /// Explicit only — never automatic. Before the canonical file is replaced it
    /// writes `<project>.before-overwrite-<UTC>.orproj` (the live document) and
    /// `<project>.disk-before-overwrite-<UTC>.orproj` (the disk document it would
    /// overwrite), so both versions remain recoverable. Returns the two paths.
    pub fn resolve_save_take_live(&mut self) -> Result<ResolvedSave, ProjectFileSessionError> {
        let disk = load_project_file(&self.project_path).map_err(storage_error)?;
        let live = self.session.project().clone();
        let disk_revision = disk.revision().value();
        let live_revision = live.revision().value();
        let stamp = utc_stamp();
        let live_copy = sibling_copy_path(&self.project_path, "before-overwrite", &stamp);
        save_project_file_atomic(&live_copy, &live).map_err(storage_error)?;
        let disk_copy = if disk != self.last_saved_project || disk != live {
            let copy = sibling_copy_path(&self.project_path, "disk-before-overwrite", &stamp);
            save_project_file_atomic(&copy, &disk).map_err(storage_error)?;
            Some(copy)
        } else {
            None
        };
        self.write_canonical(&live)?;
        self.last_saved_project = live;
        if let Some(autosaved) = self.last_autosaved_project.take() {
            self.discard_superseded_checkpoint(&autosaved);
        }
        Ok(ResolvedSave {
            live_revision,
            disk_revision,
            live_copy,
            disk_copy,
        })
    }

    /// Resolves a `PROJECT_FILE_CHANGED` conflict by reloading the disk document.
    ///
    /// Explicit only. The live document is first written to
    /// `<project>.salvaged-<UTC>.orproj` so a discard cannot destroy the only copy
    /// of the unsaved edits; the session then holds the disk document.
    pub fn resolve_save_take_disk(&mut self) -> Result<ResolvedSave, ProjectFileSessionError> {
        let disk = load_project_file(&self.project_path).map_err(storage_error)?;
        let live = self.session.project().clone();
        let disk_revision = disk.revision().value();
        let live_revision = live.revision().value();
        let stamp = utc_stamp();
        let live_copy = sibling_copy_path(&self.project_path, "salvaged", &stamp);
        save_project_file_atomic(&live_copy, &live).map_err(storage_error)?;
        self.session = ProjectSession::open(disk.clone());
        self.last_saved_project = disk;
        self.last_autosaved_project = None;
        Ok(ResolvedSave {
            live_revision,
            disk_revision,
            live_copy,
            disk_copy: None,
        })
    }

    /// Writes the canonical file, outlasting a destination another program holds.
    ///
    /// The file layer already retries a sharing violation, but its window (267 ms,
    /// see `REPLACE_ATTEMPTS`) is sized for a contended **destination**: a
    /// scanner's pass over one file. Measured 2026-11-26, a project file on a
    /// loaded Windows host stayed un-replaceable for **3.688 s** — a contended
    /// **machine**, where many processes write at once, and thirteen times the
    /// window that was there to cover it. A save is a user-initiated action whose
    /// whole cost is the wait, and losing it costs the edit, so the honest budget
    /// is the longer one.
    ///
    /// The retry lives here rather than in the file layer because a 4 s stall
    /// inside `MoveFileExW`'s loop would block every caller including the
    /// autosave, while this budget is spent only on a save the person asked for.
    /// The saved base is re-read between attempts: a destination that stayed busy
    /// for seconds may have been written by someone else in the meantime, and
    /// overwriting that would defeat the base check above.
    fn write_canonical(&self, project: &ProjectDocument) -> Result<(), ProjectFileSessionError> {
        outlast_busy_destination(
            || save_project_file_atomic(&self.project_path, project),
            || {
                let current_disk = load_project_file(&self.project_path).map_err(storage_error)?;
                if current_disk == self.last_saved_project {
                    Ok(())
                } else {
                    Err(ProjectFileSessionError::changed(
                        Some(current_disk.revision().value()),
                        Some(self.last_saved_project.revision().value()),
                    ))
                }
            },
            DESTINATION_OUTLAST,
            DESTINATION_OUTLAST_BACKOFF,
        )
    }

    /// Removes the checkpoint this save made redundant.
    ///
    /// The saved file now holds everything the snapshot held, so keeping the
    /// snapshot only lets a later open report a stale recovery copy for a
    /// project that was saved cleanly — the app's own litter read back as news.
    /// Only this session's own snapshot is removed, identified by its project
    /// and recovery revision after the save: a checkpoint another session wrote,
    /// or one for another lineage, is not this save's to delete. A failed
    /// cleanup leaves the save successful and the checkpoint in place, where the
    /// next open reports it as stale and the person can discard it deliberately.
    fn discard_superseded_checkpoint(&self, autosaved: &ProjectDocument) {
        let is_this_session = match inspect_project_recovery(&self.project_path) {
            // After the save the canonical file is at or past the snapshot, so
            // this session's own checkpoint reads back as stale.
            Ok(RecoveryInspection::Stale(metadata)) => {
                metadata.project_id == autosaved.id()
                    && metadata.recovery_revision == autosaved.revision()
            }
            Ok(RecoveryInspection::Candidate(candidate)) => {
                candidate.recovery_project() == autosaved
            }
            Ok(RecoveryInspection::None | RecoveryInspection::Conflict { .. }) | Err(_) => false,
        };
        if !is_this_session {
            return;
        }
        let _ = discard_project_recovery(&self.project_path);
    }
}

/// Whether two documents describe the same project, ignoring the revision.
///
/// Revision is a counter, not content: it records how many commands a document
/// has seen, and two documents at different revisions can be byte-identical on
/// disk apart from that counter. Every question about the person's work — is this
/// saved, may this close, is there anything to autosave — is about the content.
fn holds_same_content(left: &ProjectDocument, right: &ProjectDocument) -> bool {
    left.same_user_content(right)
}

fn check_recovery(path: &Path) -> Result<(), ProjectFileSessionError> {
    match inspect_project_recovery(path) {
        Ok(RecoveryInspection::None | RecoveryInspection::Stale(_)) => Ok(()),
        Ok(RecoveryInspection::Candidate(_) | RecoveryInspection::Conflict { .. }) => Err(
            recovery_error("a recovery checkpoint needs explicit attention"),
        ),
        Err(error) => Err(recovery_error(&error.to_string())),
    }
}

/// Runs `attempt` until it succeeds, the budget expires, or the base moves.
///
/// Split out from [`ProjectFileSession::save`] so a lane can prove all three
/// endings without a real second program holding a real file: the whole point of
/// the budget is what happens at its edges, and an edge is exactly what an
/// ordinary save cannot reach on demand.
fn outlast_busy_destination(
    mut attempt: impl FnMut() -> Result<(), ProjectStorageError>,
    mut base_still_ours: impl FnMut() -> Result<(), ProjectFileSessionError>,
    budget: Duration,
    backoff: Duration,
) -> Result<(), ProjectFileSessionError> {
    let started = Instant::now();
    loop {
        match attempt() {
            Ok(()) => return Ok(()),
            Err(ProjectStorageError::DestinationBusy(error)) => {
                if started.elapsed() >= budget {
                    return Err(storage_error(ProjectStorageError::DestinationBusy(error)));
                }
                // A destination that stayed busy for seconds may have been
                // written by someone else while we waited. The base check ran
                // before this call, but it is that much staler now, and
                // overwriting a newer file is the one outcome a save must never
                // produce.
                base_still_ours()?;
                std::thread::sleep(backoff);
            }
            Err(other) => return Err(storage_error(other)),
        }
    }
}

fn storage_error(error: ProjectStorageError) -> ProjectFileSessionError {
    let code = match &error {
        ProjectStorageError::DestinationExists => ProjectFileSessionErrorCode::DestinationExists,
        ProjectStorageError::DestinationBusy(_) => ProjectFileSessionErrorCode::DestinationBusy,
        _ => ProjectFileSessionErrorCode::StorageFailure,
    };
    ProjectFileSessionError {
        code,
        detail: error.to_string(),
        disk_revision: None,
        base_revision: None,
    }
}

fn recovery_error(detail: &str) -> ProjectFileSessionError {
    ProjectFileSessionError {
        code: ProjectFileSessionErrorCode::RecoveryRequired,
        detail: detail.to_owned(),
        disk_revision: None,
        base_revision: None,
    }
}

/// Disk/recovery status of a file-backed session, for the summary payload.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ProjectStatusSnapshot {
    pub saved_revision: u64,
    pub disk_revision: Option<u64>,
    /// `none`, `candidate` or `conflict` — the recovery sidecar's state.
    pub recovery_status: String,
    pub salvage_available: bool,
}

/// What an explicit conflict resolution wrote and kept, for the caller to report.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResolvedSave {
    pub live_revision: u64,
    pub disk_revision: u64,
    /// The recoverable copy of the live document (always written).
    pub live_copy: PathBuf,
    /// The disk document the resolution replaced, when one existed.
    pub disk_copy: Option<PathBuf>,
}

/// A UTC timestamp safe to put in a file name (`20261221T174512Z`).
fn utc_stamp() -> String {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    let days = seconds / 86_400;
    let remaining = seconds % 86_400;
    let (hour, minute, second) = (remaining / 3600, (remaining % 3600) / 60, remaining % 60);
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { year + 1 } else { year };
    format!("{year:04}{month:02}{day:02}T{hour:02}{minute:02}{second:02}Z")
}

/// `<stem>.<kind>-<stamp>.orproj` beside the canonical project file.
fn sibling_copy_path(project_path: &Path, kind: &str, stamp: &str) -> PathBuf {
    let parent = project_path.parent().unwrap_or_else(|| Path::new("."));
    let stem = project_path
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_else(|| "project".to_owned());
    parent.join(format!("{stem}.{kind}-{stamp}.orproj"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        CommandEnvelope, MediaId, MediaItem, MediaMetadata, MediaSourceRef, ProjectRevision,
        QueryEnvelope, RecoveryInspection, decode_project, inspect_project_recovery,
        save_project_file_atomic, write_recovery_checkpoint,
    };
    use serde_json::json;
    use std::{fs, io, str::FromStr};
    use uuid::Uuid;

    const PROJECT_ID: &str = "01234567-89ab-4def-8123-456789abcdef";

    struct TestDirectory(PathBuf);

    impl TestDirectory {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!("or-core-session-{}", Uuid::new_v4()));
            fs::create_dir(&path).unwrap();
            Self(path)
        }

        fn project_path(&self) -> PathBuf {
            self.0.join("sample.orproj")
        }
    }

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn document(name: &str, revision: u64) -> ProjectDocument {
        decode_project(&format!(
            r#"{{"format":"opencut-reinforced-project","schema_version":1,"project":{{"id":"{PROJECT_ID}","revision":{revision},"name":{}}}}}"#,
            serde_json::to_string(name).unwrap()
        ))
        .unwrap()
    }

    fn rename(session: &ProjectSession, name: &str) -> ApplicationRequest {
        ApplicationRequest::Command(CommandEnvelope {
            command_id: "project.rename".to_owned(),
            schema_version: 1,
            project_id: session.project_id(),
            project_instance_id: session.project_instance_id(),
            expected_project_revision: session.project_revision(),
            arguments: json!({ "name": name }),
        })
    }

    #[test]
    fn open_preserves_revision_and_dispatch_tracks_runtime_dirty_state() {
        let directory = TestDirectory::new();
        let path = directory.project_path();
        let original = document("A", 8);
        save_project_file_atomic(&path, &original).unwrap();

        let mut session = ProjectFileSession::open(&path).unwrap();
        assert_eq!(
            session.session().project_revision(),
            ProjectRevision::new(8)
        );
        assert!(!session.is_dirty());
        assert_eq!(session.session().project_id(), original.id());

        assert!(matches!(
            session.handle_application_request(rename(session.session(), "B")),
            ApplicationResponse::Command(_)
        ));
        assert!(session.is_dirty());
        assert_eq!(load_project_file(&path).unwrap(), original);

        session.save().unwrap();
        assert!(!session.is_dirty());
        assert_eq!(load_project_file(path).unwrap().name(), "B");
        assert_eq!(
            session.session().project_revision(),
            ProjectRevision::new(9)
        );
    }

    #[test]
    fn create_new_writes_a_v8_project_with_fresh_identity_and_empty_history() {
        let directory = TestDirectory::new();
        let path = directory.project_path();

        let mut session = ProjectFileSession::create_new(&path, "Exact Name ").unwrap();
        let summary = session.session().project();
        let instance_id = session.session().project_instance_id();

        assert_eq!(summary.name(), "Exact Name ");
        assert_eq!(summary.revision(), ProjectRevision::INITIAL);
        assert!(!session.is_dirty());
        assert_eq!(load_project_file(&path).unwrap(), *summary);
        let reopened = ProjectFileSession::open(&path).unwrap();
        assert_eq!(reopened.session().project_id(), summary.id());
        assert_ne!(reopened.session().project_instance_id(), instance_id);
        let undo =
            session.handle_application_request(ApplicationRequest::Command(CommandEnvelope {
                command_id: "history.undo".to_owned(),
                schema_version: 1,
                project_id: session.session().project_id(),
                project_instance_id: session.session().project_instance_id(),
                expected_project_revision: ProjectRevision::INITIAL,
                arguments: serde_json::json!({}),
            }));
        assert!(matches!(undo, ApplicationResponse::Error(_)));
    }

    #[test]
    fn opening_v1_migrates_in_memory_and_explicit_save_writes_v8_without_revision_change() {
        let directory = TestDirectory::new();
        let path = directory.project_path();
        let legacy = format!(
            r#"{{"format":"opencut-reinforced-project","schema_version":1,"project":{{"id":"{PROJECT_ID}","revision":7,"name":"Legacy"}}}}"#
        );
        std::fs::write(&path, &legacy).unwrap();

        let mut session = ProjectFileSession::open(&path).unwrap();
        assert!(!session.is_dirty());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), legacy);
        assert_eq!(
            session.session().project_revision(),
            ProjectRevision::new(7)
        );
        assert!(session.session().project().media_items().is_empty());

        session.save().unwrap();
        let saved = std::fs::read_to_string(&path).unwrap();
        let encoded: serde_json::Value = serde_json::from_str(&saved).unwrap();
        assert_eq!(
            encoded["schema_version"],
            crate::CURRENT_PROJECT_SCHEMA_VERSION
        );
        assert_eq!(
            encoded["project"]["timeline"]["sequence_frame_rate"],
            serde_json::Value::Null
        );
        assert_eq!(encoded["project"]["revision"], 7);
        assert!(!session.is_dirty());
    }

    #[test]
    fn opening_v2_with_media_stays_clean_until_explicit_v8_save() {
        let directory = TestDirectory::new();
        let path = directory.project_path();
        let item = MediaItem::new(
            MediaId::from_str("22222222-2222-4222-8222-222222222222").unwrap(),
            MediaSourceRef::local_file("file:///offline/clip.mov").unwrap(),
            MediaMetadata::from_probe(vec!["mov".to_owned()], None, 123, Vec::new()),
        )
        .unwrap();
        let legacy = serde_json::to_string(&json!({
            "format": "opencut-reinforced-project",
            "schema_version": 2,
            "project": {
                "id": PROJECT_ID,
                "revision": 11,
                "name": "Legacy with media",
                "media": [item]
            }
        }))
        .unwrap();
        fs::write(&path, &legacy).unwrap();

        let mut session = ProjectFileSession::open(&path).unwrap();
        assert!(!session.is_dirty());
        assert_eq!(fs::read_to_string(&path).unwrap(), legacy);
        assert_eq!(
            session.session().project_revision(),
            ProjectRevision::new(11)
        );
        assert_eq!(session.session().project().media_items(), &[item]);
        assert!(session.session().project().timeline().tracks().is_empty());

        session.save().unwrap();

        let saved = fs::read_to_string(&path).unwrap();
        let encoded: serde_json::Value = serde_json::from_str(&saved).unwrap();
        assert_eq!(
            encoded["schema_version"],
            crate::CURRENT_PROJECT_SCHEMA_VERSION
        );
        assert_eq!(encoded["project"]["revision"], 11);
        assert!(!session.is_dirty());
    }

    #[test]
    fn opening_v3_with_timeline_stays_clean_until_explicit_v8_save() {
        let directory = TestDirectory::new();
        let path = directory.project_path();
        let legacy = serde_json::to_string(&json!({
            "format": "opencut-reinforced-project",
            "schema_version": 3,
            "project": {
                "id": PROJECT_ID,
                "revision": 17,
                "name": "Legacy timeline",
                "media": [],
                "timeline": {"tracks": []}
            }
        }))
        .unwrap();
        fs::write(&path, &legacy).unwrap();

        let mut session = ProjectFileSession::open(&path).unwrap();
        assert!(!session.is_dirty());
        assert_eq!(fs::read_to_string(&path).unwrap(), legacy);
        assert_eq!(
            session.session().project_revision(),
            ProjectRevision::new(17)
        );
        assert!(session.session().project().timeline().tracks().is_empty());
        assert!(session.session().project().timeline().markers().is_empty());

        session.save().unwrap();

        let saved = fs::read_to_string(&path).unwrap();
        let encoded: serde_json::Value = serde_json::from_str(&saved).unwrap();
        assert_eq!(
            encoded["schema_version"],
            crate::CURRENT_PROJECT_SCHEMA_VERSION
        );
        assert_eq!(encoded["project"]["revision"], 17);
        assert!(!session.is_dirty());
    }

    #[test]
    fn opening_v4_stays_clean_until_explicit_v8_save_with_unset_rate() {
        let directory = TestDirectory::new();
        let path = directory.project_path();
        let legacy = serde_json::to_string(&json!({
            "format": "opencut-reinforced-project",
            "schema_version": 4,
            "project": {
                "id": PROJECT_ID,
                "revision": 23,
                "name": "Legacy v4",
                "media": [],
                "timeline": {"tracks": [], "markers": []}
            }
        }))
        .unwrap();
        fs::write(&path, &legacy).unwrap();

        let mut session = ProjectFileSession::open(&path).unwrap();
        assert!(!session.is_dirty());
        assert_eq!(fs::read_to_string(&path).unwrap(), legacy);
        assert_eq!(
            session.session().project_revision(),
            ProjectRevision::new(23)
        );
        assert_eq!(
            session.session().project().timeline().sequence_frame_rate(),
            None
        );

        session.save().unwrap();
        let encoded: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(
            encoded["schema_version"],
            crate::CURRENT_PROJECT_SCHEMA_VERSION
        );
        assert_eq!(encoded["project"]["revision"], 23);
        assert_eq!(
            encoded["project"]["timeline"]["sequence_frame_rate"],
            serde_json::Value::Null
        );
        assert!(!session.is_dirty());
    }

    #[test]
    fn a_salvage_keeps_edits_the_file_no_longer_allows_saving() {
        let directory = TestDirectory::new();
        let path = directory.project_path();
        let original = document("A", 4);
        save_project_file_atomic(&path, &original).unwrap();
        let mut session = ProjectFileSession::open(&path).unwrap();
        session.handle_application_request(rename(session.session(), "MINE"));

        // Somebody else replaces the file, which is what makes `save` refuse.
        let external = document("THEIRS", 4);
        save_project_file_atomic(&path, &external).unwrap();
        let external_bytes = fs::read(&path).unwrap();
        assert_eq!(
            session.save().unwrap_err().code(),
            ProjectFileSessionErrorCode::ProjectFileChanged
        );

        let kept = directory.0.join("kept.orproj");
        session.salvage_to(&kept).unwrap();

        // The work survives at a path the caller named...
        let recovered = load_project_file(&kept).unwrap();
        assert_eq!(recovered.name(), "MINE");
        // ...and the other person's file is untouched, byte for byte.
        assert_eq!(fs::read(&path).unwrap(), external_bytes);
        assert_eq!(load_project_file(&path).unwrap(), external);
        assert!(session.is_dirty(), "a salvage is not a save");
    }

    // POSIX ONLY, and the reason is the mechanism: on Windows the read-only attribute on a
    // DIRECTORY does not prevent creating files inside it (it is a property Windows itself
    // does not enforce for directories), so the fixture cannot make the folder refuse a
    // write the way `chmod 0o500` does. The Windows answer would need an ACL, which is a
    // different test of a different thing. Measured: this lane passed 835 of 836 on the
    // Windows host and failed on exactly the assertion that depends on that mechanism.
    #[cfg(unix)]
    #[test]
    fn a_salvage_into_a_read_only_folder_fails_without_touching_anything() {
        let directory = TestDirectory::new();
        let path = directory.project_path();
        save_project_file_atomic(&path, &document("A", 4)).unwrap();
        let mut session = ProjectFileSession::open(&path).unwrap();
        session.handle_application_request(rename(session.session(), "B"));

        let locked = directory.0.join("locked");
        fs::create_dir(&locked).unwrap();
        let mut permissions = fs::metadata(&locked).unwrap().permissions();
        // Only the non-unix restore needs the original bit, and the unix arm below sets a mode.
        #[cfg(not(unix))]
        let readonly = permissions.readonly();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            permissions.set_mode(0o500);
        }
        #[cfg(not(unix))]
        permissions.set_readonly(true);
        fs::set_permissions(&locked, permissions).unwrap();

        let destination = locked.join("kept.orproj");
        let outcome = session.salvage_to(&destination);

        // Restore before asserting so a failure cannot leave an unremovable folder behind.
        let mut restore = fs::metadata(&locked).unwrap().permissions();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            restore.set_mode(0o700);
        }
        #[cfg(not(unix))]
        restore.set_readonly(readonly);
        fs::set_permissions(&locked, restore).unwrap();

        assert!(outcome.is_err(), "a read-only folder cannot take a salvage");
        assert!(!destination.exists());
        assert_eq!(load_project_file(&path).unwrap().name(), "A");
        assert!(session.is_dirty());
    }

    #[test]
    fn create_new_never_clobbers_an_existing_destination() {
        let directory = TestDirectory::new();
        let path = directory.project_path();
        let existing = document("Keep me", 17);
        save_project_file_atomic(&path, &existing).unwrap();
        let original_bytes = std::fs::read(&path).unwrap();

        let error = ProjectFileSession::create_new(&path, "Replacement").unwrap_err();

        assert_eq!(error.code(), ProjectFileSessionErrorCode::DestinationExists);
        assert_eq!(std::fs::read(&path).unwrap(), original_bytes);
        assert_eq!(load_project_file(&path).unwrap(), existing);
    }

    #[test]
    fn save_rejects_same_revision_external_replacement_by_exact_document() {
        let directory = TestDirectory::new();
        let path = directory.project_path();
        let original = document("A", 4);
        save_project_file_atomic(&path, &original).unwrap();
        let mut session = ProjectFileSession::open(&path).unwrap();
        session.handle_application_request(rename(session.session(), "B"));

        let external = document("X", 4);
        save_project_file_atomic(&path, &external).unwrap();
        let error = session.save().unwrap_err();

        assert_eq!(
            error.code(),
            ProjectFileSessionErrorCode::ProjectFileChanged
        );
        assert!(session.is_dirty());
        assert_eq!(load_project_file(path).unwrap(), external);
    }

    #[test]
    fn autosave_updates_only_a_recovery_checkpoint_and_preserves_the_canonical_file() {
        let directory = TestDirectory::new();
        let path = directory.project_path();
        let base = document("A", 4);
        save_project_file_atomic(&path, &base).unwrap();
        let canonical_bytes = fs::read(&path).unwrap();
        let mut session = ProjectFileSession::open(&path).unwrap();

        session.handle_application_request(rename(session.session(), "B"));
        assert!(session.autosave_checkpoint().unwrap());
        assert_eq!(fs::read(&path).unwrap(), canonical_bytes);
        let first = match inspect_project_recovery(&path).unwrap() {
            RecoveryInspection::Candidate(candidate) => candidate.recovery_project().clone(),
            inspection => panic!("expected candidate, got {inspection:?}"),
        };
        assert_eq!(first, *session.session().project());

        session.handle_application_request(rename(session.session(), "C"));
        assert!(session.autosave_checkpoint().unwrap());
        assert_eq!(fs::read(&path).unwrap(), canonical_bytes);
        let latest = match inspect_project_recovery(&path).unwrap() {
            RecoveryInspection::Candidate(candidate) => candidate.recovery_project().clone(),
            inspection => panic!("expected updated candidate, got {inspection:?}"),
        };
        assert_eq!(latest, *session.session().project());
    }

    #[test]
    fn a_save_removes_the_snapshot_it_supersedes() {
        let directory = TestDirectory::new();
        let path = directory.project_path();
        let base = document("A", 4);
        save_project_file_atomic(&path, &base).unwrap();
        let mut session = ProjectFileSession::open(&path).unwrap();
        session.handle_application_request(rename(session.session(), "B"));
        assert!(session.autosave_checkpoint().unwrap());
        let checkpoint = directory.0.join(".sample.orproj.or-recovery");
        assert!(checkpoint.is_file());

        session.save().unwrap();

        // The save now holds everything the checkpoint held, so the checkpoint
        // is the app's own litter: a later open must not be told a stale
        // recovery copy exists for a project that was saved cleanly.
        assert!(!checkpoint.exists(), "the superseded checkpoint was kept");
        assert!(matches!(
            inspect_project_recovery(&path).unwrap(),
            RecoveryInspection::None
        ));
    }

    #[test]
    fn explicit_discard_removes_only_this_sessions_autosaved_checkpoint() {
        let directory = TestDirectory::new();
        let path = directory.project_path();
        let base = document("A", 4);
        save_project_file_atomic(&path, &base).unwrap();
        let canonical_bytes = fs::read(&path).unwrap();
        let mut session = ProjectFileSession::open(&path).unwrap();
        session.handle_application_request(rename(session.session(), "B"));
        assert!(session.autosave_checkpoint().unwrap());

        session.discard_unsaved_recovery_checkpoint().unwrap();

        assert!(matches!(
            inspect_project_recovery(&path).unwrap(),
            RecoveryInspection::None
        ));
        assert_eq!(fs::read(&path).unwrap(), canonical_bytes);
        assert!(session.is_dirty());
    }

    #[test]
    fn discard_is_refused_when_save_is_blocked_and_no_salvage_exists() {
        // A failed save followed by Discard must never destroy the only
        // recoverable version of a project.
        let directory = TestDirectory::new();
        let path = directory.project_path();
        let base = document("A", 4);
        save_project_file_atomic(&path, &base).unwrap();
        let mut session = ProjectFileSession::open(&path).unwrap();
        session.handle_application_request(rename(session.session(), "Local edit"));
        let external = document("External edit", 4);
        save_project_file_atomic(&path, &external).unwrap();

        let error = session.discard_unsaved_recovery_checkpoint().unwrap_err();
        assert_eq!(error.code(), ProjectFileSessionErrorCode::SalvageRequired);

        // Once a salvage copy exists the discard is allowed.
        assert!(session.autosave_checkpoint().unwrap());
        assert!(session.last_salvage_copy().is_some());
        session.discard_unsaved_recovery_checkpoint().unwrap();
    }

    #[test]
    fn explicit_discard_preserves_a_recovery_checkpoint_replaced_by_another_session() {
        let directory = TestDirectory::new();
        let path = directory.project_path();
        let base = document("A", 4);
        let unrelated = document("Another session", 5);
        save_project_file_atomic(&path, &base).unwrap();
        let mut session = ProjectFileSession::open(&path).unwrap();
        session.handle_application_request(rename(session.session(), "B"));
        assert!(session.autosave_checkpoint().unwrap());
        write_recovery_checkpoint(&path, &base, &unrelated).unwrap();
        let checkpoint_path = directory.0.join(".sample.orproj.or-recovery");
        let checkpoint_bytes = fs::read(&checkpoint_path).unwrap();

        session.discard_unsaved_recovery_checkpoint().unwrap();

        assert_eq!(fs::read(checkpoint_path).unwrap(), checkpoint_bytes);
        assert!(matches!(
            inspect_project_recovery(&path).unwrap(),
            RecoveryInspection::Candidate(candidate)
                if candidate.recovery_project() == &unrelated
        ));
    }

    #[test]
    fn explicit_save_promotes_its_autosaved_snapshot_to_the_canonical_project() {
        let directory = TestDirectory::new();
        let path = directory.project_path();
        let base = document("A", 4);
        save_project_file_atomic(&path, &base).unwrap();
        let mut session = ProjectFileSession::open(&path).unwrap();
        session.handle_application_request(rename(session.session(), "B"));
        assert!(session.autosave_checkpoint().unwrap());

        session.save().unwrap();

        assert!(!session.is_dirty());
        assert_eq!(
            load_project_file(&path).unwrap(),
            *session.session().project()
        );
        assert!(matches!(
            inspect_project_recovery(&path).unwrap(),
            RecoveryInspection::None
        ));
    }

    #[test]
    fn explicit_save_promotes_newer_live_state_over_its_own_autosave_checkpoint() {
        let directory = TestDirectory::new();
        let path = directory.project_path();
        let base = document("A", 4);
        save_project_file_atomic(&path, &base).unwrap();
        let mut session = ProjectFileSession::open(&path).unwrap();
        session.handle_application_request(rename(session.session(), "B"));
        assert!(session.autosave_checkpoint().unwrap());
        let checkpoint = match inspect_project_recovery(&path).unwrap() {
            RecoveryInspection::Candidate(candidate) => candidate.recovery_project().clone(),
            inspection => panic!("expected candidate, got {inspection:?}"),
        };

        session.handle_application_request(rename(session.session(), "C"));
        assert_ne!(session.session().project(), &checkpoint);

        session.save().unwrap();

        assert!(!session.is_dirty());
        assert_eq!(
            load_project_file(&path).unwrap(),
            *session.session().project()
        );
        assert!(matches!(
            inspect_project_recovery(&path).unwrap(),
            RecoveryInspection::None
        ));
    }

    #[test]
    fn media_relink_is_preserved_after_save_and_fresh_session_reopen() {
        let directory = TestDirectory::new();
        let path = directory.project_path();
        let mut session = ProjectFileSession::create_new(&path, "Relink").unwrap();
        let media_id = MediaId::generate();
        let metadata = MediaMetadata::from_probe(vec!["matroska".to_owned()], None, 123, vec![]);
        let original = MediaItem::new(
            media_id,
            MediaSourceRef::android_saf_document_uri(
                "content://com.android.providers.media.documents/document/original",
            )
            .unwrap(),
            metadata.clone(),
        )
        .unwrap();
        let replacement = MediaItem::new(
            media_id,
            MediaSourceRef::android_saf_document_uri(
                "content://com.android.providers.media.documents/document/replacement",
            )
            .unwrap(),
            metadata,
        )
        .unwrap();

        let add = CommandEnvelope::add_media(
            session.session.project_id(),
            session.session.project_instance_id(),
            session.session.project_revision(),
            original,
        );
        assert!(matches!(
            session.handle_application_request(ApplicationRequest::Command(add)),
            ApplicationResponse::Command(_)
        ));
        let relink = CommandEnvelope::relink_media(
            session.session.project_id(),
            session.session.project_instance_id(),
            session.session.project_revision(),
            replacement.clone(),
        );
        assert!(matches!(
            session.handle_application_request(ApplicationRequest::Command(relink)),
            ApplicationResponse::Command(_)
        ));

        session.save().unwrap();
        assert_eq!(
            load_project_file(&path).unwrap().media_items().first(),
            Some(&replacement)
        );
        let reopened = ProjectFileSession::open(path).unwrap();
        assert_eq!(
            reopened.session().project().media_items().first(),
            Some(&replacement)
        );
    }

    #[test]
    fn autosave_preserves_an_unrelated_recovery_candidate() {
        let directory = TestDirectory::new();
        let path = directory.project_path();
        let base = document("A", 4);
        let unrelated = document("Recovery from another session", 5);
        save_project_file_atomic(&path, &base).unwrap();
        write_recovery_checkpoint(&path, &base, &unrelated).unwrap();
        let checkpoint_bytes = fs::read(directory.0.join(".sample.orproj.or-recovery")).unwrap();
        let session = ProjectFileSession::open(&path).unwrap_err();
        assert_eq!(
            session.code(),
            ProjectFileSessionErrorCode::RecoveryRequired
        );
        discard_checkpoint_for_test(&path);
        let mut session = ProjectFileSession::open(&path).unwrap();
        session.handle_application_request(rename(session.session(), "Local edit"));
        write_recovery_checkpoint(&path, &base, &unrelated).unwrap();

        assert_eq!(
            session.autosave_checkpoint().unwrap_err().code(),
            ProjectFileSessionErrorCode::RecoveryRequired
        );
        assert_eq!(
            fs::read(directory.0.join(".sample.orproj.or-recovery")).unwrap(),
            checkpoint_bytes
        );
    }

    #[test]
    fn autosave_after_an_exact_disk_base_conflict_writes_a_salvage_copy_instead() {
        // A checkpoint applied over somebody else's save would overwrite it, so
        // the checkpoint is refused — but the unsaved work must not vanish. The
        // autosave writes it beside the canonical file as a salvage copy.
        let directory = TestDirectory::new();
        let path = directory.project_path();
        let base = document("A", 4);
        save_project_file_atomic(&path, &base).unwrap();
        let mut session = ProjectFileSession::open(&path).unwrap();
        session.handle_application_request(rename(session.session(), "Local edit"));
        let external = document("External edit", 4);
        save_project_file_atomic(&path, &external).unwrap();

        assert!(session.autosave_checkpoint().unwrap());
        let salvage = session.last_salvage_copy().unwrap().to_path_buf();
        assert!(salvage.exists(), "the salvage copy must exist");
        assert_eq!(load_project_file(&salvage).unwrap().name(), "Local edit");
        // The canonical file the other owner saved is untouched.
        assert_eq!(load_project_file(path).unwrap(), external);
    }

    /// `project.summary` on a file session reports the disk revision, the saved
    /// base revision, the recovery sidecar's state and whether a salvage exists.
    #[test]
    fn project_summary_carries_the_file_status_snapshot() {
        let directory = TestDirectory::new();
        let path = directory.project_path();
        let base = document("A", 4);
        save_project_file_atomic(&path, &base).unwrap();
        let mut session = ProjectFileSession::open(&path).unwrap();
        let request = ApplicationRequest::Query(QueryEnvelope {
            query_id: "project.summary".to_owned(),
            schema_version: 1,
            project_id: session.session().project_id(),
            project_instance_id: session.session().project_instance_id(),
            arguments: json!({}),
        });
        let ApplicationResponse::Query(result) = session.handle_application_request(request) else {
            panic!("expected a summary query result");
        };
        assert_eq!(result.saved_revision, Some(4));
        assert_eq!(result.disk_revision, Some(4));
        assert_eq!(result.recovery_status.as_deref(), Some("none"));
        assert_eq!(result.salvage_available, Some(false));
    }

    /// Reproduces the 2026-12-21 production incident: two owners of the same
    /// path — the desktop host and the web surface — each hold their own saved
    /// base; one saves, and from then on the other's save is refused forever.
    ///
    /// With the fix the conflict is structured (both revisions reported), the
    /// unsaved work is salvaged by autosave, and an explicit resolution keeps a
    /// recoverable copy of both versions instead of a dead end.
    #[test]
    fn two_owners_on_one_path_produce_a_structured_resolvable_conflict() {
        let directory = TestDirectory::new();
        let path = directory.project_path();
        let base = document("A", 4);
        save_project_file_atomic(&path, &base).unwrap();
        let mut desktop = ProjectFileSession::open(&path).unwrap();
        let mut web = ProjectFileSession::open(&path).unwrap();

        // Both edit; the web surface saves first (revision 5 on disk).
        desktop.handle_application_request(rename(desktop.session(), "Desktop edit"));
        web.handle_application_request(rename(web.session(), "Web edit"));
        web.save().unwrap();

        // The desktop session's base is now stale: its save reports the conflict
        // with both revisions and refuses to overwrite.
        let error = desktop.save().unwrap_err();
        assert_eq!(
            error.code(),
            ProjectFileSessionErrorCode::ProjectFileChanged
        );
        assert_eq!(error.disk_revision(), Some(5));
        assert_eq!(error.base_revision(), Some(4));

        // Autosave no longer loses the edit: it writes a salvage copy.
        assert!(desktop.autosave_checkpoint().unwrap());
        let salvage = desktop.last_salvage_copy().unwrap().to_path_buf();
        assert_eq!(load_project_file(&salvage).unwrap().name(), "Desktop edit");

        // Explicit resolution: the live document wins, and BOTH versions are
        // kept as recoverable copies.
        let resolved = desktop.resolve_save_take_live().unwrap();
        assert!(resolved.live_copy.exists());
        assert_eq!(
            load_project_file(&resolved.live_copy).unwrap().name(),
            "Desktop edit"
        );
        let disk_copy = resolved
            .disk_copy
            .expect("the overwritten disk version is kept");
        assert_eq!(load_project_file(&disk_copy).unwrap().name(), "Web edit");
        // The canonical file now holds the resolved live document.
        assert_eq!(load_project_file(&path).unwrap().name(), "Desktop edit");
        assert!(!desktop.is_dirty());
    }

    #[test]
    fn take_disk_salvages_the_live_edits_before_reloading() {
        let directory = TestDirectory::new();
        let path = directory.project_path();
        let base = document("A", 4);
        save_project_file_atomic(&path, &base).unwrap();
        let mut session = ProjectFileSession::open(&path).unwrap();
        session.handle_application_request(rename(session.session(), "Local edit"));
        let external = document("External edit", 4);
        save_project_file_atomic(&path, &external).unwrap();

        let resolved = session.resolve_save_take_disk().unwrap();
        assert!(resolved.live_copy.exists());
        assert_eq!(
            load_project_file(&resolved.live_copy).unwrap().name(),
            "Local edit"
        );
        assert_eq!(session.session().project().name(), "External edit");
        assert!(!session.is_dirty());
    }

    #[test]
    fn candidate_recovery_blocks_open_and_save_without_removing_checkpoint() {
        let directory = TestDirectory::new();
        let path = directory.project_path();
        let base = document("A", 4);
        let recovery = document("B", 5);
        save_project_file_atomic(&path, &base).unwrap();
        write_recovery_checkpoint(&path, &base, &recovery).unwrap();

        assert_eq!(
            ProjectFileSession::open(&path).unwrap_err().code(),
            ProjectFileSessionErrorCode::RecoveryRequired
        );
        assert!(matches!(
            inspect_project_recovery(&path).unwrap(),
            RecoveryInspection::Candidate(_)
        ));

        discard_checkpoint_for_test(&path);
        let mut session = ProjectFileSession::open(&path).unwrap();
        session.handle_application_request(rename(session.session(), "C"));
        write_recovery_checkpoint(&path, &base, &recovery).unwrap();
        assert_eq!(
            session.save().unwrap_err().code(),
            ProjectFileSessionErrorCode::RecoveryRequired
        );
        assert!(matches!(
            inspect_project_recovery(&path).unwrap(),
            RecoveryInspection::Candidate(_)
        ));
    }

    #[test]
    fn a_save_leaves_a_checkpoint_it_never_wrote_alone() {
        let directory = TestDirectory::new();
        let path = directory.project_path();
        let base = document("A", 4);
        let recovery = document("B", 5);
        save_project_file_atomic(&path, &base).unwrap();
        let mut session = ProjectFileSession::open(&path).unwrap();
        // Another session's snapshot, not this session's: saving must not eat it.
        write_recovery_checkpoint(&path, &base, &recovery).unwrap();
        session.handle_application_request(rename(session.session(), "Local edit"));

        assert_eq!(
            session.save().unwrap_err().code(),
            ProjectFileSessionErrorCode::RecoveryRequired
        );
        assert!(matches!(
            inspect_project_recovery(&path).unwrap(),
            RecoveryInspection::Candidate(_)
        ));
    }

    /// Reversing the only edit leaves the document holding what the file holds.
    ///
    /// The revision still moved, because undo is a command like any other. That
    /// counter must not be what the person is asked about: after one edit and one
    /// undo there is nothing unsaved, nothing to discard and nothing to warn
    /// about on close.
    #[test]
    fn undoing_back_to_the_saved_content_is_not_unsaved_work() {
        let directory = TestDirectory::new();
        let path = directory.project_path();
        let original = document("A", 8);
        save_project_file_atomic(&path, &original).unwrap();
        let mut session = ProjectFileSession::open(&path).unwrap();

        session.handle_application_request(rename(session.session(), "B"));
        assert!(session.is_dirty(), "the rename is unsaved work");

        let undone = ApplicationRequest::Command(CommandEnvelope::undo(
            session.session().project_id(),
            session.session().project_instance_id(),
            session.session().project_revision(),
        ));
        assert!(matches!(
            session.handle_application_request(undone),
            ApplicationResponse::Command(_)
        ));
        assert_eq!(load_project_file(&path).unwrap(), original);
        assert!(!session.is_dirty(), "the file already holds this state");
        assert!(
            !session.autosave_checkpoint().unwrap(),
            "there is nothing to snapshot"
        );
    }

    #[test]
    fn stale_recovery_allows_open_and_save_without_sidecar_cleanup() {
        let directory = TestDirectory::new();
        let path = directory.project_path();
        let base = document("A", 4);
        let recovery = document("B", 5);
        save_project_file_atomic(&path, &base).unwrap();
        write_recovery_checkpoint(&path, &base, &recovery).unwrap();
        save_project_file_atomic(&path, &recovery).unwrap();

        assert!(matches!(
            inspect_project_recovery(&path).unwrap(),
            RecoveryInspection::Stale(_)
        ));
        let mut session = ProjectFileSession::open(&path).unwrap();
        session.save().unwrap();
        assert!(matches!(
            inspect_project_recovery(&path).unwrap(),
            RecoveryInspection::Stale(_)
        ));
    }

    fn discard_checkpoint_for_test(path: &Path) {
        crate::discard_project_recovery(path).unwrap();
    }

    fn busy() -> Result<(), ProjectStorageError> {
        Err(ProjectStorageError::DestinationBusy(
            io::Error::from_raw_os_error(5),
        ))
    }

    #[test]
    fn a_save_outlasts_a_destination_that_stayed_busy_for_seconds() {
        // The measured case: on a loaded Windows host a project file stayed
        // un-replaceable for 3.688 s, thirteen times the file layer's window. A
        // budget sized to that measurement is what makes the save land, so the
        // budget is asserted against the measurement rather than against itself.
        assert!(
            DESTINATION_OUTLAST >= Duration::from_millis(3_688) * 2,
            "the outlast budget must beat the measured 3.688 s stall with margin"
        );
        let mut attempts = 0;
        let outcome = outlast_busy_destination(
            || {
                attempts += 1;
                if attempts < 3 { busy() } else { Ok(()) }
            },
            || Ok(()),
            DESTINATION_OUTLAST,
            Duration::from_millis(1),
        );
        assert!(
            outcome.is_ok(),
            "a destination that let go must not fail the save"
        );
        assert_eq!(attempts, 3);
    }

    #[test]
    fn a_destination_that_never_lets_go_is_reported_as_busy() {
        let mut attempts = 0;
        let outcome = outlast_busy_destination(
            || {
                attempts += 1;
                busy()
            },
            || Ok(()),
            Duration::from_millis(30),
            Duration::from_millis(5),
        );
        let error = outcome.expect_err("a file held for the whole budget must report");
        assert_eq!(error.code(), ProjectFileSessionErrorCode::DestinationBusy);
        assert!(
            attempts > 1,
            "the budget must be spent trying, not declared up front"
        );
    }

    #[test]
    fn a_busy_wait_that_uncovers_a_newer_file_refuses_instead_of_overwriting() {
        // The reason the base check is repeated inside the loop: a destination
        // that was busy for seconds is exactly where another process may have
        // written, and a save that outlasted it must not then clobber it.
        let mut attempts = 0;
        let outcome = outlast_busy_destination(
            || {
                attempts += 1;
                busy()
            },
            || Err(ProjectFileSessionError::changed(Some(9), Some(4))),
            DESTINATION_OUTLAST,
            Duration::from_millis(1),
        );
        let error = outcome.expect_err("a newer file must stop the save");
        assert_eq!(
            error.code(),
            ProjectFileSessionErrorCode::ProjectFileChanged
        );
        assert_eq!(
            attempts, 1,
            "the base check must run before another attempt"
        );
    }

    #[test]
    fn a_permanent_failure_is_not_retried_by_the_outlast() {
        let mut attempts = 0;
        let outcome = outlast_busy_destination(
            || {
                attempts += 1;
                Err(ProjectStorageError::DestinationExists)
            },
            || Ok(()),
            DESTINATION_OUTLAST,
            Duration::from_millis(1),
        );
        assert!(outcome.is_err());
        assert_eq!(attempts, 1, "only a busy destination is worth waiting for");
    }
}
