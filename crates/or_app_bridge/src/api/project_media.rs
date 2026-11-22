//! Media bridge methods: one-shot imports, relinking and removal, kept off the
//! timeline command surface.

use std::str::FromStr;

use or_core::{CommandEnvelope, MediaId, MediaItem, QueryEnvelope};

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

    /// The credits the open project owes, from the catalogue entries its files name.
    ///
    /// A project records which catalogue asset each imported file is, and
    /// `or assets credits --project` answers that from the file on disk. Nothing in
    /// the window asked, so the one person who needs the answer — somebody about to
    /// publish a video whose licence obliges a credit — could only get it by
    /// leaving the app and running a command they would have to know exists.
    ///
    /// Read from the SESSION rather than from the file, because the file on disk is
    /// the last save: a sound imported a minute ago is in the session and not on
    /// disk, and a credits list that omitted it would be wrong at exactly the
    /// moment it is being used to decide whether a video may ship.
    ///
    /// Deduplicated and resolved by the catalogue rather than here, so the sentence
    /// a person reads is the one the licence states and a correction in a later
    /// build reaches this list too.
    pub fn project_asset_credits(&self) -> Vec<String> {
        let Ok(described) = self.host.describe() else {
            return Vec::new();
        };
        let mut ids: Vec<String> = Vec::new();
        let mut offset = 0usize;
        loop {
            let request = QueryEnvelope::media_list(
                described.summary.project_id,
                described.summary.project_instance_id,
                offset,
                or_core::MAX_MEDIA_PAGE_SIZE,
            );
            let Ok(result) = self.query(request) else {
                break;
            };
            let Some(page) = result.media_page else {
                break;
            };
            collect_asset_ids(&page.items, &mut ids);
            match page.next_offset {
                Some(next) if next > offset => offset = next,
                _ => break,
            }
        }
        super::asset_library::asset_library_credits(ids)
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

/// The catalogue ids a page of media items names, appended without duplicates.
///
/// A separate function from the paging so the rule it encodes — one id per asset,
/// in the order the library holds them, and an item with no `asset_id` contributing
/// nothing — can be asserted without a session, a project file or an encoder.
fn collect_asset_ids(items: &[MediaItem], ids: &mut Vec<String>) {
    for item in items {
        if let Some(asset_id) = item.asset_id()
            && !ids.iter().any(|seen| seen == asset_id)
        {
            ids.push(asset_id.to_owned());
        }
    }
}


#[cfg(test)]
mod credit_tests {
    use std::str::FromStr;

    use or_core::{AssetKind, MediaMetadata, MediaSourceRef};

    use super::*;

    /// The first catalogue entry that is a sound this build renders, so the lane
    /// does not hard-code an id a later catalogue might rename.
    fn a_catalogued_sound() -> &'static str {
        or_core::ASSETS
            .iter()
            .find(|entry| entry.kind == AssetKind::SoundEffect && entry.source.bytes > 0)
            .map(|entry| entry.id)
            .expect("the catalogue ships at least one generated sound")
    }

    /// A media item with a readable, one-second WAV-shaped metadata block.
    ///
    /// Built through the document's own JSON rather than `MediaMetadata::from_probe`,
    /// which is `pub(crate)` to `or_core`: the shape here is exactly what a saved
    /// project holds, so a change to the stored representation fails this lane.
    fn item(id: &str, uri: &str, asset_id: Option<&str>) -> MediaItem {
        let id = format!("00000000-0000-4000-8000-{:012}", id.bytes().next().unwrap());
        let metadata: MediaMetadata = serde_json::from_value(serde_json::json!({
            "format_names": ["wav"],
            "duration": {"numerator": 1, "denominator": 1},
            "file_size_bytes": 2048,
            "streams": [],
        }))
        .expect("the stored metadata shape is unchanged");
        let item = MediaItem::new(
            MediaId::from_str(&id).unwrap(),
            MediaSourceRef::local_file(uri).unwrap(),
            metadata,
        )
        .unwrap();
        match asset_id {
            Some(asset_id) => item.with_asset_id(asset_id).unwrap(),
            None => item,
        }
    }

    /// One id per asset, in library order, and a file with no catalogue id
    /// contributing nothing.
    #[test]
    fn a_credit_list_names_each_asset_once_and_ignores_an_ordinary_file() {
        let sound = a_catalogued_sound();
        let items = vec![
            item("a", "file:///tmp/a.wav", Some(sound)),
            item("b", "file:///tmp/b.mp4", None),
            // The same sound imported twice is one credit, not two.
            item("c", "file:///tmp/c.wav", Some(sound)),
        ];
        let mut ids = Vec::new();
        collect_asset_ids(&items, &mut ids);
        assert_eq!(ids, vec![sound.to_owned()]);
    }

    /// The list is resolved by the catalogue, so what a person reads is the
    /// licence's own sentence rather than words this file chose.
    #[test]
    fn a_collected_id_resolves_to_the_line_the_licence_states() {
        let sound = a_catalogued_sound();
        let mut ids = Vec::new();
        collect_asset_ids(&[item("a", "file:///tmp/a.wav", Some(sound))], &mut ids);
        let credits = super::super::asset_library::asset_library_credits(ids);
        let expected = or_core::asset_entry(sound)
            .and_then(|entry| entry.attribution_line())
            .expect("a bundled sound states a credit");
        assert_eq!(credits, vec![expected.to_owned()]);
    }

    /// A library of ordinary files owes nothing rather than a blank line.
    #[test]
    fn a_project_of_ordinary_files_owes_no_credit() {
        let mut ids = Vec::new();
        collect_asset_ids(
            &[
                item("a", "file:///tmp/a.mp4", None),
                item("b", "file:///tmp/b.mp4", None),
            ],
            &mut ids,
        );
        assert!(ids.is_empty());
        assert!(super::super::asset_library::asset_library_credits(ids).is_empty());
    }
}
