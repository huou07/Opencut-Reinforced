//! Host-side beat/downbeat detection that writes ordinary timeline markers.

use std::str::FromStr;

use or_core::{MarkerId, MediaId, RationalTime};

use super::project::{
    ProjectActionResult, ProjectBridgeError, ProjectHostHandle, action_error,
    parse_session_identity,
};

#[derive(Clone, Debug)]
pub struct ProjectBeatDetectionResult {
    pub result: ProjectActionResult,
    pub detector: String,
    pub beat_count: u32,
    pub downbeat_count: u32,
    pub markers_added: u32,
    pub tempo: Option<f64>,
    pub seconds: f64,
}

fn detection_error(code: &str, message: impl Into<String>) -> ProjectActionResult {
    action_error(ProjectBridgeError {
        code: code.to_owned(),
        message: message.into(),
    })
}

impl ProjectHostHandle {
    #[allow(clippy::too_many_arguments)]
    pub fn detect_beats_for_media(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        media_id: String,
        detector: String,
        sensitivity: f64,
        min_confidence: f64,
        add_markers: bool,
        offset_numerator: i64,
        offset_denominator: u32,
    ) -> ProjectBeatDetectionResult {
        let fail = |result: ProjectActionResult| ProjectBeatDetectionResult {
            result,
            detector: detector.clone(),
            beat_count: 0,
            downbeat_count: 0,
            markers_added: 0,
            tempo: None,
            seconds: 0.0,
        };
        let (project_id, project_instance_id, revision) =
            match parse_session_identity(&project_id, &project_instance_id, expected_revision) {
                Ok(identity) => identity,
                Err(error) => return fail(action_error(error)),
            };
        let media_id = match MediaId::from_str(&media_id) {
            Ok(media_id) => media_id,
            Err(error) => {
                return fail(detection_error("INVALID_MEDIA_ID", error.to_string()));
            }
        };
        let item = match self.all_media_items() {
            Ok(items) => items.into_iter().find(|item| item.id() == media_id),
            Err(error) => return fail(action_error(error)),
        };
        let Some(item) = item else {
            return fail(detection_error(
                "MEDIA_NOT_FOUND",
                "the project has no media item with that id",
            ));
        };
        let source = match item.source().to_file_path() {
            Ok(path) => path,
            Err(_) => {
                return fail(detection_error(
                    "BEAT_SOURCE_NOT_LOCAL",
                    "beat detection needs a local audio or video file",
                ));
            }
        };
        let detection = match detector.as_str() {
            "beat-this" => {
                let manifest = or_ai::beat_model();
                let Some(root) = crate::model_store_directory() else {
                    return fail(detection_error(
                        "MODEL_STORE_UNAVAILABLE",
                        "this host has no model store",
                    ));
                };
                let Some(model_path) = or_ai::model_artifact_path(&root, &manifest) else {
                    return fail(detection_error(
                        "BEAT_MODEL_MISSING",
                        "Install the Beat This! small model from the Beats tools before detecting beats.",
                    ));
                };
                let samples = match or_media::denoise::decode_mono_at(
                    &source,
                    or_audio::beats::BEAT_THIS_RATE,
                ) {
                    Ok(samples) => samples,
                    Err(error) => {
                        return fail(detection_error("AUDIO_DECODE_FAILED", error.to_string()));
                    }
                };
                match or_audio::beats::analyse_beat_this(&model_path, &samples) {
                    Ok(result) => result,
                    Err(error) => {
                        return fail(detection_error("BEAT_INFERENCE_FAILED", error.to_string()));
                    }
                }
            }
            "bananav" => {
                let samples = match or_media::denoise::decode_mono_at(&source, 44_100) {
                    Ok(samples) => samples,
                    Err(error) => {
                        return fail(detection_error("AUDIO_DECODE_FAILED", error.to_string()));
                    }
                };
                or_audio::beats::analyse_bananav(&samples, 44_100, sensitivity)
            }
            _ => {
                return fail(detection_error(
                    "INVALID_DETECTOR",
                    "the detector must be beat-this or bananav",
                ));
            }
        };
        let offset = match RationalTime::new(offset_numerator, offset_denominator) {
            Ok(time) => time,
            Err(_) => {
                return fail(detection_error(
                    "INVALID_TIMELINE_OFFSET",
                    "the marker offset is not a valid rational time",
                ));
            }
        };
        let beats: Vec<&or_audio::beats::Beat> = detection
            .beats
            .iter()
            .filter(|beat| f64::from(beat.confidence) >= min_confidence)
            .collect();
        let mut markers_added = 0u32;
        if add_markers {
            let _ = (project_id, project_instance_id, revision);
            for (index, beat) in beats.iter().enumerate() {
                let local =
                    match RationalTime::new((beat.time * 1_000_000.0).round() as i64, 1_000_000) {
                        Ok(time) => time,
                        Err(_) => continue,
                    };
                let at = match offset.checked_add(local) {
                    Ok(time) => time,
                    Err(_) => continue,
                };
                let label = if beat.downbeat {
                    format!("Beat {} (downbeat)", index + 1)
                } else {
                    format!("Beat {}", index + 1)
                };
                let arguments = serde_json::json!({
                    "marker_id": MarkerId::generate(),
                    "timeline_time": {"numerator": at.numerator(), "denominator": at.denominator()},
                    "label": label,
                });
                match self.dispatch_named_command("timeline.marker.add", arguments) {
                    Ok(()) => markers_added += 1,
                    Err(error) => return fail(action_error(error)),
                }
            }
        }
        let beat_count = u32::try_from(beats.len()).unwrap_or(u32::MAX);
        let downbeat_count =
            u32::try_from(beats.iter().filter(|beat| beat.downbeat).count()).unwrap_or(u32::MAX);
        let message = format!(
            "{} found {beat_count} beats ({downbeat_count} downbeats) at {:.1} BPM; added {markers_added} markers.",
            detection.detector,
            detection.tempo.unwrap_or(0.0),
        );
        ProjectBeatDetectionResult {
            result: ProjectActionResult {
                succeeded: true,
                error_code: String::new(),
                message,
                view: self.project_view().ok(),
            },
            detector: detection.detector,
            beat_count,
            downbeat_count,
            markers_added,
            tempo: detection.tempo,
            seconds: detection.seconds,
        }
    }
}
