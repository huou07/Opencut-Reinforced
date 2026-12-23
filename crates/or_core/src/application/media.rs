use serde_json::Value;

use super::timeline::*;
use super::*;

impl ProjectSession {
    pub(super) fn apply_media_add(
        &mut self,
        arguments: Value,
    ) -> Result<ChangeSet, OperationError> {
        let arguments: MediaAddArguments = serde_json::from_value(arguments)
            .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
        if arguments.item.metadata().validate().is_err() {
            return Err(OperationError::new(OperationErrorCode::InvalidArguments));
        }
        ensure_media_id_available(&self.project, arguments.item.id())?;
        ensure_media_source_available(&self.project, arguments.item.source())?;

        let before_revision = self.project_revision();
        let after_revision = before_revision
            .checked_next()
            .map_err(|_| OperationError::new(OperationErrorCode::RevisionOverflow))?;
        self.project
            .try_reserve_media_items(1)
            .map_err(|_| OperationError::new(OperationErrorCode::HistoryStorageFailure))?;
        self.history
            .undo
            .try_reserve(1)
            .map_err(|_| OperationError::new(OperationErrorCode::HistoryStorageFailure))?;

        let index = self.project.media_items().len();
        let change_set = ChangeSet::media_added(arguments.item.clone(), index);
        // All validation, revision checks, and required storage allocations are complete.
        self.project
            .insert_media_for_command(arguments.item, index, after_revision);
        self.history.push_undo(change_set.clone());
        Ok(change_set)
    }

    pub(super) fn apply_media_remove(
        &mut self,
        arguments: Value,
    ) -> Result<ChangeSet, OperationError> {
        let arguments: MediaRemoveArguments = serde_json::from_value(arguments)
            .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
        let Some(index) = self
            .project
            .media_items()
            .iter()
            .position(|item| item.id() == arguments.id)
        else {
            return Err(OperationError::new(OperationErrorCode::MediaNotFound));
        };
        if self.project.timeline().references_media(arguments.id) {
            return Err(OperationError::new(OperationErrorCode::MediaInUse));
        }

        let before_revision = self.project_revision();
        let after_revision = before_revision
            .checked_next()
            .map_err(|_| OperationError::new(OperationErrorCode::RevisionOverflow))?;
        self.history
            .undo
            .try_reserve(1)
            .map_err(|_| OperationError::new(OperationErrorCode::HistoryStorageFailure))?;

        let item = self.project.media_items()[index].clone();
        let change_set = ChangeSet::media_removed(item, index);
        // All validation, revision checks, and history allocation are complete.
        self.project.remove_media_for_command(index, after_revision);
        self.history.push_undo(change_set.clone());
        Ok(change_set)
    }

    pub(super) fn apply_media_relink(
        &mut self,
        arguments: Value,
    ) -> Result<ChangeSet, OperationError> {
        let arguments: MediaRelinkArguments = serde_json::from_value(arguments)
            .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
        if arguments.item.metadata().validate().is_err() {
            return Err(OperationError::new(OperationErrorCode::InvalidArguments));
        }
        let Some(index) = self
            .project
            .media_items()
            .iter()
            .position(|item| item.id() == arguments.item.id())
        else {
            return Err(OperationError::new(OperationErrorCode::MediaNotFound));
        };
        let before = self.project.media_items()[index].clone();
        // A relink states a new file and says nothing about which catalogue asset
        // the bytes are, so an item that does not restate the credit keeps the one
        // the project already recorded. Without this, replacing a file with a copy
        // of itself at another path would silently drop the credit a licence owes.
        let item = arguments
            .item
            .inheriting_asset_of(&before)
            .and_then(|item| item.inheriting_credit_of(&before))
            .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
        if before == item && !arguments.force {
            return Ok(ChangeSet::default());
        }
        if self
            .project
            .media_items()
            .iter()
            .enumerate()
            .any(|(candidate_index, other)| {
                candidate_index != index && other.source() == item.source()
            })
        {
            return Err(OperationError::new(
                OperationErrorCode::MediaSourceAlreadyExists,
            ));
        }
        self.project
            .timeline()
            .validate_replacing_media(self.project.media_items(), &item)
            .map_err(|_| OperationError::new(OperationErrorCode::TimelineMediaIncompatible))?;

        let after_revision = self
            .project_revision()
            .checked_next()
            .map_err(|_| OperationError::new(OperationErrorCode::RevisionOverflow))?;
        self.history
            .undo
            .try_reserve(1)
            .map_err(|_| OperationError::new(OperationErrorCode::HistoryStorageFailure))?;

        let change_set = ChangeSet::media_relinked(before, item.clone(), index)?;
        self.project
            .replace_media_for_command(index, item, after_revision);
        self.history.push_undo(change_set.clone());
        Ok(change_set)
    }

    /// Records (or clears) the resolution, frame rate and generation
    /// configuration a generated media item was produced with.
    pub(super) fn apply_media_set_generation(
        &mut self,
        arguments: Value,
    ) -> Result<ChangeSet, OperationError> {
        let arguments: MediaSetGenerationArguments = serde_json::from_value(arguments)
            .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
        let Some(index) = self
            .project
            .media_items()
            .iter()
            .position(|item| item.id() == arguments.media_id)
        else {
            return Err(OperationError::new(OperationErrorCode::MediaNotFound));
        };
        let before = self.project.media_items()[index].clone();
        let after = before
            .clone()
            .with_generation(arguments.generation)
            .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
        if before == after {
            return Ok(ChangeSet::default());
        }
        let after_revision = self
            .project_revision()
            .checked_next()
            .map_err(|_| OperationError::new(OperationErrorCode::RevisionOverflow))?;
        self.history
            .undo
            .try_reserve(1)
            .map_err(|_| OperationError::new(OperationErrorCode::HistoryStorageFailure))?;
        let change_set = ChangeSet::media_relinked(before, after.clone(), index)?;
        self.project
            .replace_media_for_command(index, after, after_revision);
        self.history.push_undo(change_set.clone());
        Ok(change_set)
    }

    /// Sets the project-level resolution and frame rate generated videos are
    /// produced at. A value outside the supported bounds is refused rather than
    /// clamped: a silent clamp would make the generated file disagree with the
    /// setting that asked for it.
    pub(super) fn apply_project_ai_generation_set(
        &mut self,
        arguments: Value,
    ) -> Result<ChangeSet, OperationError> {
        let arguments: ProjectAiGenerationSetArguments = serde_json::from_value(arguments)
            .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
        let after = crate::AiVideoGenerationSettings::new(
            arguments.width,
            arguments.height,
            arguments.frame_rate,
        )
        .ok_or_else(|| OperationError::new(OperationErrorCode::InvalidArguments))?;
        let before = self.project.ai_generation_settings();
        if before == Some(after) {
            return Ok(ChangeSet::default());
        }
        let after_revision = self
            .project_revision()
            .checked_next()
            .map_err(|_| OperationError::new(OperationErrorCode::RevisionOverflow))?;
        self.history
            .undo
            .try_reserve(1)
            .map_err(|_| OperationError::new(OperationErrorCode::HistoryStorageFailure))?;
        let change_set = ChangeSet::project_ai_generation_changed(before, Some(after))?;
        self.project
            .set_ai_generation_for_command(Some(after), after_revision);
        self.history.push_undo(change_set.clone());
        Ok(change_set)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MediaAddArguments {
    item: MediaItem,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MediaRemoveArguments {
    id: MediaId,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MediaRelinkArguments {
    item: MediaItem,
    /// Apply the update even when the new item equals the old one: `3d update`
    /// passes this so a changed model file (same scene text) is applied instead
    /// of a silent no-op.
    #[serde(default)]
    force: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MediaSetGenerationArguments {
    media_id: MediaId,
    #[serde(default)]
    generation: Option<crate::MediaGenerationMetadata>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectAiGenerationSetArguments {
    width: u32,
    height: u32,
    frame_rate: crate::RationalRate,
}

pub(super) fn deserialize_canonical_media_id<'de, D>(deserializer: D) -> Result<MediaId, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = String::deserialize(deserializer)?;
    let id = value.parse::<MediaId>().map_err(serde::de::Error::custom)?;
    if id.to_string() != value {
        return Err(serde::de::Error::custom(
            "media ID must use canonical lowercase UUID text",
        ));
    }
    Ok(id)
}
