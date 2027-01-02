//! Media bridge methods: one-shot imports, relinking and removal, kept off the
//! timeline command surface.

use std::str::FromStr;

use or_core::{CommandEnvelope, MediaId, MediaItem, QueryEnvelope};

use super::project::{
    ProjectBridgeError, ProjectHostHandle, action_error, parse_session_identity,
    prepare_import_source,
};
use super::views::{
    DeliveryDifferenceView, DeliveryReceiptView, MediaCleanupResultView, ProjectActionResult,
    ProjectMissingMediaRelinkView, ProjectMissingMediaSkipView,
};

/// What a receipt says, given the snapshot the project resolves to now.
///
/// A free function rather than a method body because every interesting answer is
/// about the two snapshots rather than about a live host: a host owns a project lock,
/// and a lane that needs one to ask "does a receipt from another project read as
/// agreement" tests the host instead of the answer.
///
/// `current` is an Option because a host can be closed by the time a person opens the
/// receipt: the delivered file's own facts still answer, and only the comparison is
/// missing. That is different from a receipt that cannot be read, which the caller
/// answers with `None` before reaching here.
#[cfg(test)]
fn describe_receipt(
    destination: String,
    sidecar: String,
    receipt: &or_core::RenderSnapshot,
    current: Option<&or_core::RenderSnapshot>,
) -> DeliveryReceiptView {
    describe_receipt_with_delivery(destination, sidecar, receipt, current, None)
}

fn describe_receipt_with_delivery(
    destination: String,
    sidecar: String,
    receipt: &or_core::RenderSnapshot,
    current: Option<&or_core::RenderSnapshot>,
    delivery: Option<&or_core::DeliveryRecord>,
) -> DeliveryReceiptView {
    let encoding = delivery.and_then(|record| record.encoding.as_ref());
    let delivery_facts = |view: &mut DeliveryReceiptView| {
        if let Some(record) = delivery {
            view.width = record.width;
            view.height = record.height;
            view.frame_rate_numerator = record.frame_rate_numerator;
            view.frame_rate_denominator = record.frame_rate_denominator;
            view.encoder = record.encoder.clone().unwrap_or_default();
            view.video_quality = record.quality.clone();
        }
        if let Some(encoding) = encoding {
            view.codec = encoding.codec.clone();
            view.video_quality = encoding.video_quality.clone();
            view.bit_depth = encoding.bit_depth;
            view.video_bitrate_bps = encoding.video_bitrate_bps.unwrap_or(0);
            view.video_crf = encoding.video_crf;
            view.encode_preset = encoding.encode_preset.clone();
            view.prores_profile = encoding.prores_profile.clone().unwrap_or_default();
            view.audio_codec = encoding.audio_codec.clone();
            view.audio_bitrate_bps = encoding.audio_bitrate_bps;
            view.audio_sample_rate = encoding.audio_sample_rate;
            view.audio_bit_depth = encoding.audio_bit_depth.clone();
            view.audio_channels = encoding.audio_channels;
            view.frame_rate_numerator = encoding.export_frame_rate_numerator;
            view.frame_rate_denominator = encoding.export_frame_rate_denominator;
        }
    };
    let Some(current) = current else {
        let mut view = DeliveryReceiptView {
            path: destination,
            sidecar,
            readable: true,
            clips: receipt.clips.len(),
            digest: receipt.digest.clone(),
            current_digest: String::new(),
            belongs_to_this_project: true,
            differences: Vec::new(),
            sequence_differences: Vec::new(),
            compared: false,
            codec: String::new(),
            width: 0,
            height: 0,
            frame_rate_numerator: 0,
            frame_rate_denominator: 0,
            encoder: String::new(),
            video_quality: String::new(),
            bit_depth: 0,
            audio_codec: String::new(),
            audio_bitrate_bps: 0,
            audio_sample_rate: 0,
            audio_bit_depth: String::new(),
            audio_channels: 0,
            prores_profile: String::new(),
            video_bitrate_bps: 0,
            video_crf: None,
            encode_preset: None,
        };
        delivery_facts(&mut view);
        return view;
    };
    // A receipt from ANOTHER project compares as "no differences", because
    // `differences` answers empty when the ids disagree. Reporting that as agreement
    // is the defect `or project receipt` already refuses, and it is the same defect
    // here — two unrelated files would read as agreeing with each other.
    let belongs_to_this_project = current.project == receipt.project;
    let differences = if belongs_to_this_project {
        current
            .differences(receipt)
            .into_iter()
            .map(|difference| DeliveryDifferenceView {
                clip_id: difference.clip_id,
                kind: difference.kind.to_owned(),
                track: difference.track as u32,
                clip: difference.clip as u32,
            })
            .collect()
    } else {
        Vec::new()
    };
    // The exposure, kept apart from the clip list because it is a separate fact: a
    // window that drew only the clip rows would show "nothing moved" for a delivery
    // whose shutter or canvas changed every frame.
    let sequence = if belongs_to_this_project {
        current
            .sequence_differences(receipt)
            .into_iter()
            .map(str::to_owned)
            .collect()
    } else {
        Vec::new()
    };
    let mut view = DeliveryReceiptView {
        path: destination,
        sidecar,
        readable: true,
        clips: receipt.clips.len(),
        digest: receipt.digest.clone(),
        current_digest: current.digest.clone(),
        belongs_to_this_project,
        differences,
        sequence_differences: sequence,
        compared: true,
        codec: String::new(),
        width: 0,
        height: 0,
        frame_rate_numerator: 0,
        frame_rate_denominator: 0,
        encoder: String::new(),
        video_quality: String::new(),
        bit_depth: 0,
        audio_codec: String::new(),
        audio_bitrate_bps: 0,
        audio_sample_rate: 0,
        audio_bit_depth: String::new(),
        audio_channels: 0,
        prores_profile: String::new(),
        video_bitrate_bps: 0,
        video_crf: None,
        encode_preset: None,
    };
    delivery_facts(&mut view);
    view
}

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
            Ok(result) => {
                // The cleaned-audio scratch folder had no cap (2026-12-28
                // survey): keep its newest 64 files, they are re-made on demand.
                if result
                    .destination
                    .parent()
                    .and_then(|parent| parent.file_name())
                    .is_some_and(|name| name == "audio-cleanup")
                {
                    or_web::prune_directory_to_newest(
                        result.destination.parent().unwrap_or(&result.destination),
                        64,
                    );
                }
                MediaCleanupResultView {
                    succeeded: true,
                    error_code: String::new(),
                    message: String::new(),
                    destination: result.destination.display().to_string(),
                    noise_floor_db: result.noise_floor_db,
                    reduction_db: result.reduction_db,
                    bytes_written: result.bytes_written,
                }
            }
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
    pub fn relink_media(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        media_id: String,
        path: String,
    ) -> ProjectActionResult {
        self.relink_media_recording(
            project_id,
            project_instance_id,
            expected_revision,
            media_id,
            path,
            None,
        )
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

    /// Relinks every missing source to a file a folder listing offered.
    ///
    /// The window can reach one broken source through the row menu, which is right
    /// for one file; a folder that moved breaks every file in it, and the CLI
    /// answers that case in one command. This is the same command for the window,
    /// and it decides with the same function the CLI uses:
    /// `or_core::match_missing_source`, so the two surfaces cannot relink different
    /// files from the same candidates.
    ///
    /// `candidates` is what the app's folder picker returned — a flat list of file
    /// URIs, because that is what the picker produces — and the source each entry
    /// belongs to is already known from the project. Each relink is dispatched with
    /// the revision the session reports AT THAT MOMENT, because the previous one
    /// moved it: a batch that sent the revision it started with would be refused as
    /// a conflict from the second file on and silently fix only the first.
    #[allow(clippy::too_many_arguments)]
    pub fn relink_missing_media(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        candidates: Vec<String>,
    ) -> ProjectMissingMediaRelinkView {
        let (project_id, project_instance_id, _revision) =
            match parse_session_identity(&project_id, &project_instance_id, expected_revision) {
                Ok(identity) => identity,
                Err(error) => {
                    return ProjectMissingMediaRelinkView {
                        succeeded: false,
                        error_code: error.code,
                        error_message: error.message,
                        relinked: Vec::new(),
                        skipped: Vec::new(),
                    };
                }
            };
        let Ok(described) = self.host.describe() else {
            return ProjectMissingMediaRelinkView {
                succeeded: false,
                error_code: "PROJECT_UNAVAILABLE".to_owned(),
                error_message: "The project could not be read.".to_owned(),
                relinked: Vec::new(),
                skipped: Vec::new(),
            };
        };
        // Two forms reach this: the picker's `file:` URIs and native paths, because
        // a caller holding the picker's answer has URIs and one that walked a folder
        // has paths. A candidate neither form can read becomes a path anyway rather
        // than being dropped, because dropping turns every source into "nothing
        // matched" — a folder full of files reported as empty.
        let candidates: Vec<std::path::PathBuf> = candidates
            .iter()
            .map(|candidate| {
                or_core::MediaSourceUri::parse(candidate)
                    .ok()
                    .and_then(|uri| uri.to_file_path().ok())
                    .unwrap_or_else(|| std::path::PathBuf::from(candidate))
            })
            .collect();
        let mut relinked: Vec<String> = Vec::new();
        let mut skipped: Vec<ProjectMissingMediaSkipView> = Vec::new();
        // The page is read once, before any relink moves the revision: what is
        // missing is a fact about the project, and re-reading it after each dispatch
        // would spend one query per file for an answer that does not change.
        let mut missing: Vec<(String, or_core::MediaSourceRef)> = Vec::new();
        let mut offset = 0usize;
        loop {
            let request = QueryEnvelope::media_list(
                described.summary.project_id,
                described.summary.project_instance_id,
                offset,
                or_core::MAX_MEDIA_PAGE_SIZE,
                None,
            );
            let Ok(result) = self.query(request) else {
                break;
            };
            let Some(page) = result.media_page else {
                break;
            };
            for item in &page.items {
                if item.source().is_available() {
                    continue;
                }
                missing.push((item.id().to_string(), item.source().clone()));
            }
            match page.next_offset {
                Some(next) if next > offset => offset = next,
                _ => break,
            }
        }
        for (media_id, source) in missing {
            match or_core::match_missing_source(&source, candidates.iter().cloned()) {
                or_core::MissingSourceMatch::One(path) => {
                    let Some(parsed) = MediaId::from_str(&media_id).ok() else {
                        continue;
                    };
                    let Ok(prepared) = prepare_import_source(&path.to_string_lossy()) else {
                        skipped.push(ProjectMissingMediaSkipView {
                            media_id,
                            reason: "the file could not be read".to_owned(),
                            candidates: Vec::new(),
                        });
                        continue;
                    };
                    // The credit is restated when the file this folder offered under the
                    // missing source's own name is a DIFFERENT catalogue entry: a batch of
                    // replacements is exactly where a person swaps one synthesised sound
                    // for another, and inheriting the old credit would print a licence for
                    // an asset the bytes are not. A file that is no entry keeps the credit,
                    // because a move is not a claim that the file stopped being the same
                    // asset (the rule `or_core::MediaItem::inheriting_asset_of` states).
                    let restated = std::fs::read(&path)
                        .ok()
                        .and_then(|bytes| or_core::catalogue_entry_for_bytes(&bytes));
                    let Ok(built) = MediaItem::new(
                        parsed,
                        prepared.source().clone(),
                        prepared.metadata().clone(),
                    ) else {
                        skipped.push(ProjectMissingMediaSkipView {
                            media_id,
                            reason: "the file is not one this project can hold".to_owned(),
                            candidates: Vec::new(),
                        });
                        continue;
                    };
                    let item = match restated {
                        Some(id) => match built.with_asset_id(id) {
                            Ok(item) => item,
                            Err(_) => {
                                skipped.push(ProjectMissingMediaSkipView {
                                    media_id,
                                    reason: "the file's catalogue entry could not be recorded"
                                        .to_owned(),
                                    candidates: Vec::new(),
                                });
                                continue;
                            }
                        },
                        None => built,
                    };
                    // The revision is read HERE, between files: the previous relink
                    // moved it, and a batch that sent the revision it started with
                    // would fix the first file and report a conflict for the rest.
                    let Ok(current) = self.host.describe() else {
                        skipped.push(ProjectMissingMediaSkipView {
                            media_id,
                            reason: "the project could not be read between files".to_owned(),
                            candidates: Vec::new(),
                        });
                        continue;
                    };
                    let result = self.dispatch_command(CommandEnvelope::relink_media(
                        project_id,
                        project_instance_id,
                        current.summary.project_revision,
                        item,
                    ));
                    if result.succeeded {
                        relinked.push(media_id);
                    } else {
                        skipped.push(ProjectMissingMediaSkipView {
                            media_id,
                            reason: result.message,
                            candidates: Vec::new(),
                        });
                    }
                }
                or_core::MissingSourceMatch::None => skipped.push(ProjectMissingMediaSkipView {
                    media_id,
                    reason: "no chosen file carries that name".to_owned(),
                    candidates: Vec::new(),
                }),
                or_core::MissingSourceMatch::Ambiguous(paths) => {
                    skipped.push(ProjectMissingMediaSkipView {
                        media_id,
                        reason: "more than one chosen file carries that name".to_owned(),
                        candidates: paths
                            .iter()
                            .map(|path| path.to_string_lossy().into_owned())
                            .collect(),
                    })
                }
            }
        }
        ProjectMissingMediaRelinkView {
            succeeded: true,
            error_code: String::new(),
            error_message: String::new(),
            relinked,
            skipped,
        }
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
                None,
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

    /// Reads the receipt an export left beside its output, and compares it with this
    /// project.
    ///
    /// The export dialog promises "a receipt named after the file is written beside
    /// it, so you can tell later which project and which settings produced this".
    /// The CLI could keep that promise — `or project receipt` — and the window could
    /// not, so the one person the sentence is addressed to had to leave the app and
    /// run a command they would have to know exists.
    ///
    /// The path is the delivered file (or the sequence FOLDER), not the sidecar: a
    /// person knows what they exported, and `episode.mp4.snapshot.json` is a name the
    /// app chose on their behalf. Answering `None` for a delivery with no receipt
    /// distinguishes "the receipt could not be read" from "this project agrees with
    /// it", which are different sentences to show.
    pub fn delivery_receipt(&self, destination: String) -> Option<DeliveryReceiptView> {
        let sidecar = or_core::snapshot_sidecar_path(std::path::Path::new(&destination));
        let text = std::fs::read_to_string(&sidecar).ok()?;
        let receipt: or_core::RenderSnapshot = serde_json::from_str(&text).ok()?;
        let delivery = std::fs::read(or_core::delivery_sidecar_path(std::path::Path::new(
            &destination,
        )))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<or_core::DeliveryRecord>(&bytes).ok());
        let current = self.host.render_snapshot().ok();
        Some(describe_receipt_with_delivery(
            destination,
            sidecar.to_string_lossy().into_owned(),
            &receipt,
            current.as_ref(),
            delivery.as_ref(),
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

    use or_core::{AssetKind, MediaMetadata, MediaSourceRef, RenderSnapshot};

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

    /// The batch fixes more than the first file.
    ///
    /// The revision moves on every relink, so a batch that sent the revision it
    /// STARTED with would be refused as a conflict from the second file on and
    /// report one relink for a folder of four. This lane is the reason the revision
    /// is re-read between files rather than passed in once: something has to fail
    /// when that stops being true.
    #[test]
    fn a_batch_relink_fixes_every_missing_source_not_only_the_first() {
        use crate::api::project::tests::{TestHostDirectory, handle_without_artifact_service};

        let directory = TestHostDirectory::new();
        let host = handle_without_artifact_service(&directory);
        let project = host.project_view().unwrap();
        let mut hosts: Vec<(String, String)> = Vec::new();
        // Two sources, each in its own folder, so both go missing at once and both
        // candidates are offered together.
        for (index, wavelength) in [440_usize, 660].into_iter().enumerate() {
            let folder = directory.root().join(format!("origin-{index}"));
            std::fs::create_dir_all(&folder).unwrap();
            let file = folder.join(format!("tone-{index}.wav"));
            let samples: Vec<i16> = (0..48_000)
                .map(|sample| {
                    let phase =
                        sample as f64 * 2.0 * std::f64::consts::PI * wavelength as f64 / 48_000.0;
                    (phase.sin() * 8_000.0) as i16
                })
                .collect();
            let mut bytes: Vec<u8> = Vec::new();
            bytes.extend_from_slice(b"RIFF");
            let data_len = (samples.len() * 2) as u32;
            bytes.extend_from_slice(&(36 + data_len).to_le_bytes());
            bytes.extend_from_slice(b"WAVEfmt ");
            bytes.extend_from_slice(&16_u32.to_le_bytes());
            bytes.extend_from_slice(&1_u16.to_le_bytes());
            bytes.extend_from_slice(&1_u16.to_le_bytes());
            bytes.extend_from_slice(&48_000_u32.to_le_bytes());
            bytes.extend_from_slice(&96_000_u32.to_le_bytes());
            bytes.extend_from_slice(&2_u16.to_le_bytes());
            bytes.extend_from_slice(&16_u16.to_le_bytes());
            bytes.extend_from_slice(b"data");
            bytes.extend_from_slice(&data_len.to_le_bytes());
            for sample in &samples {
                bytes.extend_from_slice(&sample.to_le_bytes());
            }
            std::fs::write(&file, &bytes).unwrap();
            // The revision moves on every import, so each one is sent the revision
            // the session reports NOW; sending the one the lane started with is a
            // stale-base conflict from the second file on.
            let revision = host.project_view().unwrap().revision;
            let action = host.import_media(
                project.project_id.clone(),
                project.project_instance_id.clone(),
                revision,
                file.to_string_lossy().into_owned(),
            );
            let item = action.view;
            assert!(
                item.is_some(),
                "the import must succeed: {} {}",
                action.error_code,
                action.message
            );
            // Audio is copied into the project's own media folder, so the source
            // that can go missing is that project-owned copy.
            let suffix = format!("tone-{index}.wav");
            let page = host
                .list_media_page(0, 10, None)
                .expect("the library answers");
            let view = page
                .items
                .iter()
                .find(|item| item.source_uri.ends_with(&suffix))
                .expect("the imported media is in the library");
            let stored = or_core::MediaSourceRef::local_file(&view.source_uri)
                .expect("stored source uri")
                .to_file_path()
                .expect("stored source path");
            assert!(
                stored.is_file(),
                "audio is copied into the project: {stored:?}"
            );
            hosts.push((
                stored.file_name().unwrap().to_string_lossy().into_owned(),
                stored.to_string_lossy().into_owned(),
            ));
        }
        // Both project-owned copies leave together, the way a moved folder takes them.
        let moved = directory.root().join("moved");
        std::fs::create_dir_all(&moved).unwrap();
        for (_, path) in &hosts {
            let name = std::path::Path::new(path).file_name().unwrap().to_owned();
            std::fs::rename(path, moved.join(&name)).unwrap();
        }
        let candidates: Vec<String> = hosts
            .iter()
            .map(|(name, _)| moved.join(name).to_string_lossy().into_owned())
            .collect();
        let current = host.project_view().unwrap();
        let view = host.relink_missing_media(
            current.project_id.clone(),
            current.project_instance_id.clone(),
            current.revision,
            candidates,
        );
        assert!(
            view.succeeded,
            "the batch must run: {} {}",
            view.error_code, view.error_message
        );
        assert_eq!(
            view.relinked.len(),
            hosts.len(),
            "every missing source must be relinked, not only the first: {} skipped {:?}",
            view.relinked.len(),
            view.skipped
                .iter()
                .map(|skip| &skip.reason)
                .collect::<Vec<_>>()
        );
        let after = host.project_view().unwrap();
        assert!(
            after.revision > current.revision,
            "the relinks must move the revision"
        );
    }

    /// A folder that offers another catalogue entry under a missing source's own name
    /// restates the credit through the BATCH door too.
    ///
    /// The single-file relink learned this on 2026-12-06; the batch path kept inheriting
    /// the recorded id, so the app's "Relink Missing…" could replace all four sounds of a
    /// project with different ones and the credits list — the list the export dialog
    /// prints — would still name the originals. Both doors now ask the same question,
    /// which is why the answer lives in `or_core::catalogue_entry_for_bytes`.
    #[test]
    fn a_batch_relink_restates_a_credit_whose_bytes_are_another_entry() {
        use crate::api::project::tests::{TestHostDirectory, handle_without_artifact_service};

        let directory = TestHostDirectory::new();
        let host = handle_without_artifact_service(&directory);
        let (tick, click) = two_catalogued_sounds();
        let origin = directory.root().join("origin");
        std::fs::create_dir_all(&origin).unwrap();
        let tick_file = origin.join("tone.wav");
        std::fs::write(&tick_file, tick_bytes(&tick)).unwrap();
        let project = host.project_view().unwrap();
        let imported = host.import_media_recording(
            project.project_id.clone(),
            project.project_instance_id.clone(),
            project.revision,
            tick_file.to_string_lossy().into_owned(),
            Some(tick.clone()),
        );
        assert!(
            imported.succeeded,
            "the import must run: {}",
            imported.message
        );
        let page = host
            .list_media_page(0, 10, None)
            .expect("the library answers");
        let imported_view = page
            .items
            .iter()
            .find(|item| item.source_uri.ends_with("tone.wav"))
            .expect("the imported media is in the library");
        let stored = or_core::MediaSourceRef::local_file(&imported_view.source_uri)
            .expect("stored source uri")
            .to_file_path()
            .expect("stored source path");
        assert!(
            stored.is_file(),
            "audio is copied into the project: {stored:?}"
        );
        let stored_name = stored.file_name().expect("stored file name").to_owned();

        // The folder offers CLICK's bytes under the project copy's own name.
        let replaced = directory.root().join("replaced");
        std::fs::create_dir_all(&replaced).unwrap();
        let offered = replaced.join(&stored_name);
        std::fs::write(&offered, tick_bytes(&click)).unwrap();
        std::fs::remove_file(&stored).unwrap();
        let _ = std::fs::remove_file(&tick_file);

        let current = host.project_view().unwrap();
        let view = host.relink_missing_media(
            current.project_id.clone(),
            current.project_instance_id.clone(),
            current.revision,
            vec![offered.to_string_lossy().into_owned()],
        );
        assert!(
            view.succeeded,
            "the batch must run: {} {}",
            view.error_code, view.error_message
        );
        assert_eq!(
            view.relinked.len(),
            1,
            "one source was missing: {:?}",
            view.skipped
        );

        // The recorded ID is the fact, not the sentence: every bundled sound states the
        // same attribution, so a credits list cannot tell two of them apart and a lane
        // that compared sentences would pass while the project named the wrong asset.
        let page = host
            .list_media_page(0, 10, None)
            .expect("the library answers");
        assert_eq!(
            page.items[0].asset_id.as_deref(),
            Some(click.as_str()),
            "the credit must follow the bytes: the batch offered {} under the name of {}",
            click,
            tick
        );
    }

    /// The bytes of a catalogue sound, rendered by this build.
    fn tick_bytes(id: &str) -> Vec<u8> {
        or_audio::sfx::render_wav_by_id(id).expect("a generated catalogue sound")
    }

    /// Two catalogue sounds whose bytes differ, so a lane can tell them apart.
    fn two_catalogued_sounds() -> (String, String) {
        let mut ids = or_core::ASSETS
            .iter()
            .filter(|entry| entry.kind == or_core::AssetKind::SoundEffect && entry.source.bytes > 0)
            .map(|entry| entry.id.to_owned());
        let first = ids.next().expect("a first generated sound");
        let second = ids.next().expect("a second generated sound");
        (first, second)
    }

    /// A WAV file this host can probe, written into `directory`.
    ///
    /// A real file rather than a hand-written `MediaItem`: the relink path probes
    /// the replacement, so a lane that skips the probe would not exercise the code
    /// the app calls.
    fn write_wav(directory: &std::path::Path, name: &str, wavelength: usize) -> std::path::PathBuf {
        std::fs::create_dir_all(directory).unwrap();
        let file = directory.join(name);
        let samples: Vec<i16> = (0..48_000)
            .map(|sample| {
                let phase =
                    sample as f64 * 2.0 * std::f64::consts::PI * wavelength as f64 / 48_000.0;
                (phase.sin() * 8_000.0) as i16
            })
            .collect();
        let mut bytes: Vec<u8> = Vec::new();
        bytes.extend_from_slice(b"RIFF");
        let data_len = (samples.len() * 2) as u32;
        bytes.extend_from_slice(&(36 + data_len).to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16_u32.to_le_bytes());
        bytes.extend_from_slice(&1_u16.to_le_bytes());
        bytes.extend_from_slice(&1_u16.to_le_bytes());
        bytes.extend_from_slice(&48_000_u32.to_le_bytes());
        bytes.extend_from_slice(&96_000_u32.to_le_bytes());
        bytes.extend_from_slice(&2_u16.to_le_bytes());
        bytes.extend_from_slice(&16_u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&data_len.to_le_bytes());
        for sample in &samples {
            bytes.extend_from_slice(&sample.to_le_bytes());
        }
        std::fs::write(&file, &bytes).unwrap();
        file
    }

    /// A relink that NAMES the entry restates the credit, and one that says nothing
    /// keeps it — through the bridge the window actually calls.
    ///
    /// The engine's rule is asserted in `or_core`; what this lane adds is that the
    /// bridge's two entry points reach different rules, because the app now chooses
    /// between them by asking the catalogue what the replacement's bytes are. A
    /// `relink_media_recording` that dropped its `asset_id` would leave the window's
    /// correction silently ineffective while every engine lane stayed green.
    #[test]
    fn a_relink_that_names_an_asset_restates_the_credit_and_one_that_does_not_keeps_it() {
        use crate::api::project::tests::{TestHostDirectory, handle_without_artifact_service};

        let directory = TestHostDirectory::new();
        let host = handle_without_artifact_service(&directory);
        let first = write_wav(&directory.root().join("a"), "tick.wav", 440);
        let second = write_wav(&directory.root().join("b"), "click.wav", 660);
        let project = host.project_view().unwrap();
        let imported = host.import_media_recording(
            project.project_id.clone(),
            project.project_instance_id.clone(),
            project.revision,
            first.to_string_lossy().into_owned(),
            Some(a_catalogued_sound().to_owned()),
        );
        assert!(
            imported.succeeded,
            "{} {}",
            imported.error_code, imported.message
        );
        assert!(imported.view.is_some(), "the import answers the project");
        let media_id = host
            .list_media_page(0, 10, None)
            .expect("the library answers")
            .items[0]
            .media_id
            .clone();
        // A sound other than the one recorded, so the two answers cannot coincide.
        let other = or_core::ASSETS
            .iter()
            .find(|entry| {
                entry.kind == AssetKind::SoundEffect
                    && entry.source.bytes > 0
                    && entry.id != a_catalogued_sound()
            })
            .map(|entry| entry.id)
            .expect("the catalogue ships more than one sound");

        // One: silence keeps the recorded credit, which is what a moved file needs.
        let silent = host.relink_media(
            project.project_id.clone(),
            project.project_instance_id.clone(),
            host.project_view().unwrap().revision,
            media_id.clone(),
            second.to_string_lossy().into_owned(),
        );
        assert!(silent.succeeded, "{} {}", silent.error_code, silent.message);
        let kept = host
            .list_media_page(0, 10, None)
            .expect("the library answers");
        assert_eq!(
            kept.items[0].asset_id.as_deref(),
            Some(a_catalogued_sound()),
            "a relink that says nothing must not drop the credit a licence owes"
        );

        // Two: a stated id wins, which is how the window corrects a wrong credit.
        let stated = host.relink_media_recording(
            project.project_id.clone(),
            project.project_instance_id.clone(),
            host.project_view().unwrap().revision,
            media_id,
            second.to_string_lossy().into_owned(),
            Some(other.to_owned()),
        );
        assert!(stated.succeeded, "{} {}", stated.error_code, stated.message);
        let restated = host
            .list_media_page(0, 10, None)
            .expect("the library answers");
        assert_eq!(
            restated.items[0].asset_id.as_deref(),
            Some(other),
            "a caller that says what the bytes are is the one that knows"
        );
    }

    /// A receipt written for another project must not read as agreement.
    ///
    /// `differences()` answers an empty list when the two snapshots name different
    /// projects, so a receipt from somebody else's delivery would otherwise be shown
    /// as "this project would render the same settings" — a sentence about a file it
    /// has nothing to do with. `or project receipt` refuses this; the window must too.
    #[test]
    fn a_receipt_from_another_project_is_not_agreement() {
        let mine = snapshot_naming("11111111-1111-4111-8111-111111111111");
        let theirs = snapshot_naming("22222222-2222-4222-8222-222222222222");
        let view = describe_receipt(
            "/tmp/delivered.mp4".to_owned(),
            "/tmp/delivered.mp4.snapshot.json".to_owned(),
            &theirs,
            Some(&mine),
        );
        assert!(view.readable);
        assert!(!view.belongs_to_this_project, "the ids disagree");
        assert!(view.compared, "both snapshots were in hand");
        assert!(
            view.differences.is_empty(),
            "no difference list is invented for a project this receipt does not describe"
        );
    }

    /// A receipt must not read as agreement about a delivery exposed differently.
    ///
    /// Every clip can agree while the shutter that gathered each frame's light, or
    /// the canvas every clip was scaled into, changed — neither belongs to a clip,
    /// so the clip rows alone would show "nothing moved" for a delivery that cannot
    /// look the same.
    #[test]
    fn a_receipt_reports_an_exposure_change_the_clip_rows_cannot_see() {
        let delivered = snapshot_naming("11111111-1111-4111-8111-111111111111");
        let mut shot = delivered.clone();
        shot.sequence.shutter_basis_points = 5_000;
        shot.digest = "b".repeat(64);
        let view = describe_receipt(
            "/tmp/delivered.mp4".to_owned(),
            "/tmp/delivered.mp4.snapshot.json".to_owned(),
            &delivered,
            Some(&shot),
        );
        assert!(view.belongs_to_this_project);
        assert!(
            view.differences.is_empty(),
            "no clip moved, which is why the clip list alone could not see this"
        );
        assert_eq!(view.sequence_differences, vec!["shutter".to_owned()]);
    }

    /// A receipt this project's own delivery wrote, and an edit since, names the clip.
    #[test]
    fn a_receipt_this_project_wrote_and_an_edit_since_names_what_moved() {
        let delivered = snapshot_naming("11111111-1111-4111-8111-111111111111");
        // The project now resolves to a different snapshot for the same id: the digest
        // differs, which is what an edit looks like.
        let mut edited = delivered.clone();
        edited.digest = "b".repeat(64);
        edited.clips[0].digest = "c".repeat(64);
        let view = describe_receipt(
            "/tmp/delivered.mp4".to_owned(),
            "/tmp/delivered.mp4.snapshot.json".to_owned(),
            &delivered,
            Some(&edited),
        );
        assert!(view.belongs_to_this_project);
        assert!(view.compared);
        assert_eq!(view.differences.len(), 1, "one clip moved");
        assert_eq!(view.differences[0].kind, "changed");
        assert_eq!(view.differences[0].clip_id, "clip-a");
        assert_ne!(view.digest, view.current_digest);
    }

    /// A host that has gone leaves the file's own facts and no comparison.
    ///
    /// "No differences" here would claim an agreement nobody checked, so the view
    /// says `compared: false` instead of an empty list standing for agreement.
    #[test]
    fn a_receipt_opened_after_the_host_closed_claims_no_comparison() {
        let delivered = snapshot_naming("11111111-1111-4111-8111-111111111111");
        let view = describe_receipt(
            "/tmp/delivered.mp4".to_owned(),
            "/tmp/delivered.mp4.snapshot.json".to_owned(),
            &delivered,
            None,
        );
        assert!(!view.compared, "the host had gone, so nothing was compared");
        assert!(view.differences.is_empty());
        assert_eq!(view.digest, delivered.digest);
    }

    /// A snapshot with one clip, named after the project it belongs to.
    fn snapshot_naming(project: &str) -> RenderSnapshot {
        RenderSnapshot {
            schema_version: or_core::RENDER_SNAPSHOT_SCHEMA_VERSION,
            project: project.to_owned(),
            sequence: or_core::SnapshotSequence::default(),
            clips: vec![or_core::ClipSnapshot {
                track: 0,
                clip: 0,
                clip_id: "clip-a".to_owned(),
                digest: "a".repeat(64),
            }],
            digest: "0".repeat(64),
        }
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
