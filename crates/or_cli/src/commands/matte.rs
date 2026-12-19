use super::*;

const MATTE_ACTIONS: [&str; 4] = ["models", "install", "render", "remove"];

pub(super) fn run_matte(args: &[OsString], json: bool) -> Result<String, CliError> {
    let Some(action) = args.first().and_then(|value| value.to_str()) else {
        return Err(CliError::usage(
            json,
            format!("expected matte {}", join_actions(&MATTE_ACTIONS)),
        ));
    };
    match action {
        "models" => {
            let options = Options::parse(&args[1..], &[], &[], json)?;
            let _ = options;
            let root = or_app_bridge::model_store_directory()
                .ok_or_else(|| CliError::usage(json, "no model store on this host"))?;
            let rows: Vec<Value> = or_ai::matting_models()
                .into_iter()
                .map(|manifest| {
                    let installed = or_ai::model_artifact_present(&root, &manifest);
                    json!({
                        "model_id": manifest.model_id,
                        "license": manifest.license,
                        "provenance": manifest.provenance,
                        "size_bytes": manifest.size_bytes,
                        "source": manifest.source,
                        "installed": installed,
                    })
                })
                .collect();
            if json {
                Ok(json_string(
                    json!({"model_root": root.display().to_string(), "models": rows}),
                ))
            } else {
                let mut out = format!("Model store: {}\n", root.display());
                for row in &rows {
                    out.push_str(&format!(
                        "- {} ({}, {:.1} MB) {}\n",
                        row["model_id"].as_str().unwrap_or(""),
                        row["license"].as_str().unwrap_or(""),
                        row["size_bytes"].as_f64().unwrap_or(0.0) / 1_048_576.0,
                        if row["installed"].as_bool().unwrap_or(false) {
                            "installed"
                        } else {
                            "not installed"
                        }
                    ));
                }
                Ok(out)
            }
        }
        "install" => {
            let options = Options::parse(&args[1..], &["--model", "--file"], &[], json)?;
            let model_id = required_name(&options, "--model", json)?;
            let file = required_path(&options, "--file", json)?;
            let manifest = or_ai::matting_model(&model_id)
                .ok_or_else(|| CliError::usage(json, "unknown matting model; use matte models"))?;
            let root = or_app_bridge::model_store_directory()
                .ok_or_else(|| CliError::usage(json, "no model store on this host"))?;
            if or_ai::model_artifact_present(&root, &manifest) {
                if json {
                    return Ok(json_string(
                        json!({"model_id": model_id, "installed": true}),
                    ));
                }
                return Ok(format!(
                    "{model_id} is already installed in {}",
                    root.display()
                ));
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
                    "matte",
                    "MODEL_INSTALL_FAILED",
                    error.to_string(),
                )),
            }
        }
        "remove" => {
            let options = Options::parse(&args[1..], &["--model"], &[], json)?;
            let model_id = required_name(&options, "--model", json)?;
            let manifest = or_ai::matting_model(&model_id)
                .ok_or_else(|| CliError::usage(json, "unknown matting model; use matte models"))?;
            let root = or_app_bridge::model_store_directory()
                .ok_or_else(|| CliError::usage(json, "no model store on this host"))?;
            if !or_ai::model_artifact_present(&root, &manifest) {
                return Err(CliError::new(
                    4,
                    json,
                    "matte",
                    "MODEL_NOT_INSTALLED",
                    format!("{model_id} is not installed in {}", root.display()),
                ));
            }
            or_ai::remove_installed_model(&root, &manifest).map_err(|error| {
                CliError::new(4, json, "matte", "MODEL_REMOVE_FAILED", error.to_string())
            })?;
            if json {
                Ok(json_string(json!({
                    "model_id": model_id,
                    "installed": false,
                    "removed": true,
                })))
            } else {
                Ok(format!("Removed {model_id} from {}", root.display()))
            }
        }
        "render" => {
            let options = Options::parse(
                &args[1..],
                &["--model", "--input", "--out", "--edge-shift", "--feather"],
                &[],
                json,
            )?;
            let model_id = options
                .value("--model")
                .and_then(|v| v.to_str())
                .unwrap_or("u2netp")
                .to_owned();
            let manifest = or_ai::matting_model(&model_id)
                .ok_or_else(|| CliError::usage(json, "unknown matting model"))?;
            let root = or_app_bridge::model_store_directory()
                .ok_or_else(|| CliError::usage(json, "no model store on this host"))?;
            let model_path = or_ai::model_artifact_path(&root, &manifest)
                .ok_or_else(|| CliError::usage(json, "install the matting model first"))?;
            let input = required_path(&options, "--input", json)?;
            let out = required_path(&options, "--out", json)?;
            let bytes =
                std::fs::read(&input).map_err(|error| CliError::io_at(error, &input, json))?;
            let edge_shift = options
                .value("--edge-shift")
                .map(|v| optional_i32_from(v, "--edge-shift", json))
                .transpose()?
                .unwrap_or(0) as i16;
            let feather = options
                .value("--feather")
                .map(|v| parse_u32(v, "--feather", json))
                .transpose()?
                .unwrap_or(0) as u16;
            let started = Instant::now();
            let png = or_media::matting::apply_background_removal_png(
                &model_path,
                &model_id,
                &bytes,
                or_media::matting::MatteSettings {
                    edge_shift_basis_points: edge_shift,
                    feather_basis_points: feather,
                },
            )
            .map_err(|error| CliError::new(4, json, "matte", "MATTE_FAILED", error.to_string()))?;
            if let Some(parent) = out.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|error| CliError::io_at(error, parent, json))?;
            }
            std::fs::write(&out, png).map_err(|error| CliError::io_at(error, &out, json))?;
            let elapsed = started.elapsed().as_millis() as u64;
            if json {
                Ok(json_string(json!({
                    "output": out.display().to_string(),
                    "model_id": model_id,
                    "render_ms": elapsed,
                })))
            } else {
                Ok(format!("Rendered matte {} in {elapsed} ms", out.display()))
            }
        }
        _ => Err(CliError::usage(
            json,
            format!(
                "unknown matte action; expected {}",
                join_actions(&MATTE_ACTIONS)
            ),
        )),
    }
}

fn optional_i32_from(value: &OsStr, flag: &str, json: bool) -> Result<i32, CliError> {
    value
        .to_str()
        .and_then(|text| text.parse::<i32>().ok())
        .ok_or_else(|| CliError::usage(json, format!("{flag} must be an integer")))
}
