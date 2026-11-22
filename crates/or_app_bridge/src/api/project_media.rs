//! Media bridge methods: one-shot imports, relinking and removal, kept off the
//! timeline command surface.

use std::str::FromStr;

use or_core::{CommandEnvelope, MediaId, MediaItem};

use super::project::{
    ProjectBridgeError, ProjectHostHandle, action_error, parse_session_identity,
    prepare_import_source,
};
use super::views::{MediaCleanupResultView, ProjectActionResult};

impl ProjectHostHandle {
    /// Imports one file, optionally recording the catalogue asset its bytes are.
    ///
    /// `asset_id` is what makes the credit answerable from the project: a fader, a
    /// licence correction in a later build, or `or assets credits --project` all
    /// need to know which entry produced a file, and the file's own bytes are the
    /// only other witness — a witness the editor would have to hash on every open.
    pub fn import_media_recording(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        path: String,
        asset_id: Option<String>,
    ) -> ProjectActionResult {
        let (project_id, project_instance_id, revision) =
            match parse_session_identity(&project_id, &project_instance_id, expected_revision) {
                Ok(identity) => identity,
                Err(error) => return action_error(error),
            };
        let item = match prepare_import_source(&path) {
            Ok(item) => item,
            Err(error) => {
                let mut message = error.to_string();
                // A missing `moov` is the signature of a recording that is still
                // being written or a copy that was interrupted, not of a codec
                // the editor refuses. Say what to do instead of repeating the
                // backend's English reason alone.
                if let or_core::MediaImportError::Probe(probe) = &error
                    && probe
                        .diagnostic()
                        .is_some_and(|detail| detail.contains("moov atom not found"))
                {
                    message.push_str(
                        " The file may still be recording or was not fully copied; \
                         finish writing it and import again.",
                    );
                }
                return ProjectActionResult {
                    succeeded: false,
                    error_code: error.code_str().to_owned(),
                    message,
                    view: None,
                };
            }
        };
        let item = match asset_id.as_deref() {
            Some(asset_id) => match item.with_asset_id(asset_id) {
                Ok(item) => item,
                Err(error) => {
                    return ProjectActionResult {
                        succeeded: false,
                        error_code: "INVALID_ASSET".to_owned(),
                        message: error.invalid_asset_message().to_owned(),
                        view: None,
                    };
                }
            },
            None => item,
        };
        self.dispatch_command(CommandEnvelope::add_media(
            project_id,
            project_instance_id,
            revision,
            item,
        ))
    }

    /// Imports one file as ordinary media, recording no catalogue asset.
    pub fn import_media(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        path: String,
    ) -> ProjectActionResult {
        self.import_media_recording(
            project_id,
            project_instance_id,
            expected_revision,
            path,
            None,
        )
    }

    /// Reduces noise in one media file and writes the result to `destination`.
    ///
    /// This is a file-to-file media operation, not a project mutation: no project is
    /// opened, nothing in one changes, and the result is ordinary media the caller
    /// can import and compare. The noise floor is derived from the material when
    /// `noise_floor_db` is `None`, because a constant would leave the noise in one
    /// recording and eat the audio in another.
    pub fn clean_up_audio(
        &self,
        source: String,
        destination: String,
        noise_floor_db: Option<i32>,
        reduction_db: u32,
    ) -> MediaCleanupResultView {
        if reduction_db == 0 {
            return MediaCleanupResultView::failure(
                "INVALID_ARGUMENTS",
                "reduction cannot be zero",
            );
        }
        let source_path = std::path::PathBuf::from(&source);
        let destination_path = std::path::PathBuf::from(&destination);
        let noise_floor_db = match noise_floor_db {
            Some(value) => value,
            None => match or_core::measure_noise_floor(&source_path) {
                Ok(value) => value,
                Err(error) => {
                    return MediaCleanupResultView::failure(
                        error.code().as_str(),
                        format!(
                            "could not measure the noise floor: {}",
                            error.code().as_str()
                        ),
                    );
                }
            },
        };
        match or_core::clean_audio_file(
            &source_path,
            &destination_path,
            noise_floor_db,
            reduction_db,
        ) {
            Ok(result) => MediaCleanupResultView {
                succeeded: true,
                error_code: String::new(),
                message: String::new(),
                destination: result.destination.display().to_string(),
                noise_floor_db: result.noise_floor_db,
                reduction_db: result.reduction_db,
                bytes_written: result.bytes_written,
            },
            Err(error) => MediaCleanupResultView::failure(
                error.code().as_str(),
                format!("noise reduction failed: {}", error.code().as_str()),
            ),
        }
    }

    /// Re-probes a replacement source without changing the target media identity.
    ///
    /// `asset_id` restates which catalogue entry the new bytes are. Absent means the
    /// app says nothing, and the command keeps whatever credit the project recorded,
    /// so replacing a moved file with a copy of itself at another path does not
    /// delete a credit the licence requires.
    pub fn relink_media(&self, project_id: String, project_instance_id: String, expected_revision: u64, media_id: String, path: String) -> ProjectActionResult {
        self.relink_media_recording(project_id, project_instance_id, expected_revision, media_id, path, None)
    }

    /// The same, stating the catalogue asset the replacement file is.
    pub fn relink_media_recording(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        media_id: String,
        path: String,
        asset_id: Option<String>,
    ) -> ProjectActionResult {
        let (project_id, project_instance_id, revision) =
            match parse_session_identity(&project_id, &project_instance_id, expected_revision) {
                Ok(identity) => identity,
                Err(error) => return action_error(error),
            };
        let media_id = match MediaId::from_str(&media_id) {
            Ok(media_id) => media_id,
            Err(error) => {
                return action_error(ProjectBridgeError {
                    code: "INVALID_MEDIA_ID".to_owned(),
                    message: error.to_string(),
                });
            }
        };
        let prepared = match prepare_import_source(&path) {
            Ok(item) => item,
            Err(error) => {
                return ProjectActionResult {
                    succeeded: false,
                    error_code: error.code_str().to_owned(),
                    message: error.to_string(),
                    view: None,
                };
            }
        };
        let item = match MediaItem::new(
            media_id,
            prepared.source().clone(),
            prepared.metadata().clone(),
        ) {
            Ok(item) => item,
            Err(error) => {
                return action_error(ProjectBridgeError {
                    code: "INVALID_MEDIA_METADATA".to_owned(),
                    message: error.to_string(),
                });
            }
        };
        let item = match asset_id.as_deref() {
            Some(asset_id) => match item.with_asset_id(asset_id) {
                Ok(item) => item,
                Err(error) => {
                    return ProjectActionResult {
                        succeeded: false,
                        error_code: "INVALID_ASSET".to_owned(),
                        message: error.invalid_asset_message().to_owned(),
                        view: None,
                    };
                }
            },
            None => item,
        };
        self.dispatch_command(CommandEnvelope::relink_media(
            project_id,
            project_instance_id,
            revision,
            item,
        ))
    }

    pub fn remove_media(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        media_id: String,
    ) -> ProjectActionResult {
        let (project_id, project_instance_id, revision) =
            match parse_session_identity(&project_id, &project_instance_id, expected_revision) {
                Ok(identity) => identity,
                Err(error) => return action_error(error),
            };
        let media_id = match MediaId::from_str(&media_id) {
            Ok(media_id) => media_id,
            Err(error) => {
                return action_error(ProjectBridgeError {
                    code: "INVALID_MEDIA_ID".to_owned(),
                    message: error.to_string(),
                });
            }
        };
        self.dispatch_command(CommandEnvelope::remove_media(
            project_id,
            project_instance_id,
            revision,
            media_id,
        ))
    }
}
