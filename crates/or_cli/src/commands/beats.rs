use super::*;

const BEATS_ACTIONS: [&str; 3] = ["models", "install", "analyze"];

fn detect_audio(
    source: &Path,
    detector: &str,
    sensitivity: f64,
    json: bool,
) -> Result<or_audio::beats::BeatDetection, CliError> {
    let started = Instant::now();
    let result = match detector {
        "beat-this" => {
            let manifest = or_ai::beat_model();
            let root = or_app_bridge::model_store_directory()
                .ok_or_else(|| CliError::usage(json, "no model store on this host"))?;
            let model_path = or_ai::model_artifact_path(&root, &manifest)
                .ok_or_else(|| CliError::usage(json, "install the beat-this-small0 model first"))?;
            let samples =
                or_media::denoise::decode_mono_at(source, or_audio::beats::BEAT_THIS_RATE)
                    .map_err(|error| {
                        CliError::new(4, json, "beats", "AUDIO_DECODE_FAILED", error.to_string())
                    })?;
            or_audio::beats::analyse_beat_this(&model_path, &samples).map_err(|error| {
                CliError::new(4, json, "beats", "BEAT_INFERENCE_FAILED", error.to_string())
            })?
        }
        "bananav" => {
            let samples = or_media::denoise::decode_mono_at(source, 44_100).map_err(|error| {
                CliError::new(4, json, "beats", "AUDIO_DECODE_FAILED", error.to_string())
            })?;
            or_audio::beats::analyse_bananav(&samples, 44_100, sensitivity)
        }
        other => {
            return Err(CliError::usage(
                json,
                format!("unknown detector {other}; expected beat-this or bananav"),
            ));
        }
    };
    let _ = started;
    Ok(result)
}

fn render_detection(detection: &or_audio::beats::BeatDetection, json: bool) -> String {
    if json {
        let beats: Vec<Value> = detection
            .beats
            .iter()
            .map(|beat| {
                json!({
                    "time": beat.time,
                    "confidence": beat.confidence,
                    "downbeat": beat.downbeat,
                })
            })
            .collect();
        json_string(json!({
            "detector": detection.detector,
            "seconds": detection.seconds,
            "tempo": detection.tempo,
            "beat_count": detection.beats.len(),
            "downbeat_count": detection.beats.iter().filter(|b| b.downbeat).count(),
            "beats": beats,
        }))
    } else {
        format!(
            "{}: {} beats ({} downbeats), tempo {:.2} BPM, {:.2}s",
            detection.detector,
            detection.beats.len(),
            detection.beats.iter().filter(|b| b.downbeat).count(),
            detection.tempo.unwrap_or(0.0),
            detection.seconds
        )
    }
}

pub(super) fn run_beats(args: &[OsString], json: bool) -> Result<String, CliError> {
    let Some(action) = args.first().and_then(|value| value.to_str()) else {
        return Err(CliError::usage(
            json,
            format!("expected beats {}", join_actions(&BEATS_ACTIONS)),
        ));
    };
    match action {
        "models" => {
            let root = or_app_bridge::model_store_directory()
                .ok_or_else(|| CliError::usage(json, "no model store on this host"))?;
            let manifest = or_ai::beat_model();
            let installed = or_ai::model_artifact_present(&root, &manifest);
            if json {
                Ok(json_string(json!({
                    "model_root": root.display().to_string(),
                    "model_id": manifest.model_id,
                    "license": manifest.license,
                    "provenance": manifest.provenance,
                    "size_bytes": manifest.size_bytes,
                    "source": manifest.source,
                    "installed": installed,
                })))
            } else {
                Ok(format!(
                    "{} ({}) {}\n{}",
                    manifest.model_id,
                    manifest.license,
                    if installed {
                        "installed"
                    } else {
                        "not installed"
                    },
                    root.display()
                ))
            }
        }
        "install" => {
            let options = Options::parse(&args[1..], &["--file"], &[], json)?;
            let file = required_path(&options, "--file", json)?;
            let manifest = or_ai::beat_model();
            let root = or_app_bridge::model_store_directory()
                .ok_or_else(|| CliError::usage(json, "no model store on this host"))?;
            if or_ai::model_artifact_present(&root, &manifest) {
                if json {
                    return Ok(json_string(
                        json!({"model_id": manifest.model_id, "installed": true}),
                    ));
                }
                return Ok(format!("{} is already installed", manifest.model_id));
            }
            let source =
                std::fs::File::open(&file).map_err(|error| CliError::io_at(error, &file, json))?;
            match or_ai::install_verified_model(&root, &manifest, source, || false) {
                Ok(installed) => {
                    if json {
                        Ok(json_string(json!({
                            "model_id": installed.model_id,
                            "installed": true,
                            "path": installed.path.display().to_string(),
                            "sha256": installed.sha256,
                        })))
                    } else {
                        Ok(format!(
                            "Installed {} to {}",
                            installed.model_id,
                            installed.path.display()
                        ))
                    }
                }
                Err(error) => Err(CliError::new(
                    4,
                    json,
                    "beats",
                    "MODEL_INSTALL_FAILED",
                    error.to_string(),
                )),
            }
        }
        "analyze" => {
            let options = Options::parse(
                &args[1..],
                &["--source", "--detector", "--sensitivity"],
                &[],
                json,
            )?;
            let source = required_path(&options, "--source", json)?;
            let detector = options
                .value("--detector")
                .and_then(|v| v.to_str())
                .unwrap_or("beat-this");
            let sensitivity = options
                .value("--sensitivity")
                .and_then(|v| v.to_str())
                .and_then(|v| v.parse::<f64>().ok())
                .unwrap_or(50.0);
            let detection = detect_audio(&source, detector, sensitivity, json)?;
            Ok(render_detection(&detection, json))
        }
        _ => Err(CliError::usage(
            json,
            format!(
                "unknown beats action; expected {}",
                join_actions(&BEATS_ACTIONS)
            ),
        )),
    }
}

pub(super) fn timeline_detect_beats(options: &Options, json: bool) -> Result<String, CliError> {
    let (path, attached) = media_project_path(options, json)?;
    let media_id = parse_media_id(&required_name(options, "--media", json)?, json)?;
    let detector = options
        .value("--detector")
        .and_then(|v| v.to_str())
        .unwrap_or("beat-this");
    let sensitivity = options
        .value("--sensitivity")
        .and_then(|v| v.to_str())
        .and_then(|v| v.parse::<f64>().ok())
        .unwrap_or(50.0);
    let min_confidence = options
        .value("--min-confidence")
        .and_then(|v| v.to_str())
        .and_then(|v| v.parse::<f64>().ok())
        .unwrap_or(0.5) as f32;
    let add_markers = match options.value("--markers") {
        Some(value) => match value.to_str() {
            Some("true") => true,
            Some("false") => false,
            _ => return Err(CliError::usage(json, "--markers must be true or false")),
        },
        None => true,
    };
    let offset = match options.value("--offset") {
        Some(value) => parse_cli_rational(
            value
                .to_str()
                .ok_or_else(|| CliError::usage(json, "--offset must be text"))?,
            "--offset",
            json,
        )?,
        None => RationalTime::zero(),
    };
    let item = timeline_query(
        &path,
        attached,
        "media.get",
        json!({"media_id": media_id}),
        json,
    )?
    .media_item
    .ok_or_else(|| CliError::operation_message(json, "media.get returned no media item"))?;
    let source = item
        .source()
        .to_file_path()
        .map_err(|_| CliError::usage(json, "beat detection needs a local audio/video file"))?;
    let detection = detect_audio(&source, detector, sensitivity, json)?;
    let beats: Vec<&or_audio::beats::Beat> = detection
        .beats
        .iter()
        .filter(|beat| beat.confidence >= min_confidence)
        .collect();
    let mut added = 0usize;
    if add_markers {
        for (index, beat) in beats.iter().enumerate() {
            let local = RationalTime::new((beat.time * 1_000_000.0).round() as i64, 1_000_000)
                .map_err(|_| CliError::usage(json, "beat time is not representable"))?;
            let at = offset
                .checked_add(local)
                .map_err(|_| CliError::usage(json, "beat time overflows the timeline"))?;
            let label = if beat.downbeat {
                format!("Beat {} (downbeat)", index + 1)
            } else {
                format!("Beat {}", index + 1)
            };
            timeline_mutation(
                &path,
                attached,
                "timeline.marker.add",
                json!({
                    "marker_id": MarkerId::generate(),
                    "timeline_time": rational_value(at),
                    "label": label,
                }),
                json,
            )?;
            added += 1;
        }
    }
    if json {
        Ok(json_string(json!({
            "detector": detection.detector,
            "media_id": media_id,
            "source": source.display().to_string(),
            "seconds": detection.seconds,
            "tempo": detection.tempo,
            "beat_count": beats.len(),
            "downbeat_count": beats.iter().filter(|b| b.downbeat).count(),
            "markers_added": added,
            "beats": beats.iter().map(|beat| json!({
                "time": beat.time,
                "confidence": beat.confidence,
                "downbeat": beat.downbeat,
            })).collect::<Vec<_>>(),
        })))
    } else {
        Ok(format!(
            "{} found {} beats ({} downbeats), tempo {:.1} BPM; added {} markers",
            detection.detector,
            beats.len(),
            beats.iter().filter(|b| b.downbeat).count(),
            detection.tempo.unwrap_or(0.0),
            added
        ))
    }
}
