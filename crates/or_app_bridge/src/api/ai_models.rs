//! Local AI model catalog and installation for matting and beat detection.
//!
//! The CLI already installs all three models through `or_ai`'s verified
//! installer. This module is the one GUI-facing door to the same manifest list
//! and the same model store, so a model installed from the app and one installed
//! from `or matte install` are the same file.

use std::fs::File;

use or_ai::ModelManifest;

/// Whether a model's catalog `source` is a direct file download.
///
/// The matting models point at GitHub release assets (`.../u2netp.onnx`,
/// `.../isnet-general-use.onnx`) — the app can fetch and verify those itself.
/// The beat model's `source` is the project page (`.../CPJKU/beat_this`), not a
/// file, so it stays install-from-file. A `source` counts as a file URL when it
/// is HTTPS and its path ends in a known model-file extension.
fn is_direct_file_url(source: &str) -> bool {
    let trimmed = source.trim();
    let Some(rest) = trimmed.strip_prefix("https://") else {
        return false;
    };
    let path = rest.split(['?', '#']).next().unwrap_or(rest);
    let Some(name) = path.rsplit('/').next() else {
        return false;
    };
    let lower = name.to_ascii_lowercase();
    [".onnx", ".bin", ".safetensors", ".pt", ".pth", ".tflite"]
        .iter()
        .any(|extension| lower.ends_with(extension) && lower.len() > extension.len())
}

#[derive(Clone, Debug)]
pub struct AiModelInfoView {
    pub model_id: String,
    pub label: String,
    /// Stable machine kind: `matte` or `beats`.
    pub task: String,
    pub task_label: String,
    pub summary: String,
    pub license: String,
    pub provenance: String,
    pub source: String,
    pub size_bytes: u64,
    pub sha256: String,
    pub installed: bool,
}

#[derive(Clone, Debug)]
pub struct AiModelCatalogView {
    pub store_root: String,
    pub models: Vec<AiModelInfoView>,
}

#[derive(Clone, Debug)]
pub struct AiModelActionResult {
    pub ok: bool,
    pub model_id: String,
    pub installed: bool,
    pub code: String,
    pub message: String,
}

fn failure(model_id: &str, code: &str, message: impl Into<String>) -> AiModelActionResult {
    AiModelActionResult {
        ok: false,
        model_id: model_id.to_owned(),
        installed: false,
        code: code.to_owned(),
        message: message.into(),
    }
}

fn manifest_for(id: &str) -> Option<(ModelManifest, &'static str, &'static str, &'static str)> {
    if let Some(manifest) = or_ai::matting_model(id) {
        let (label, summary) = match id {
            "u2netp" => (
                "U2-Netp background removal",
                "Compact matting model for photo and video background removal.",
            ),
            "isnet-general" => (
                "IS-Net general background removal",
                "Higher-detail matting model for hair and fine edges; larger file.",
            ),
            _ => ("Background removal model", "Local matting model."),
        };
        return Some((manifest, "matte", label, summary));
    }
    let beat = or_ai::beat_model();
    if beat.model_id == id {
        return Some((
            beat,
            "beats",
            "Beat This! small0",
            "Finds beats and downbeats so markers can be generated on a timeline.",
        ));
    }
    None
}

fn model_view(
    manifest: &ModelManifest,
    task: &str,
    label: &str,
    summary: &str,
    root: Option<&std::path::Path>,
) -> AiModelInfoView {
    AiModelInfoView {
        model_id: manifest.model_id.clone(),
        label: label.to_owned(),
        task: task.to_owned(),
        task_label: if task == "matte" {
            "Background removal".to_owned()
        } else {
            "Beat detection".to_owned()
        },
        summary: summary.to_owned(),
        license: manifest.license.clone(),
        provenance: manifest.provenance.clone(),
        source: manifest.source.clone(),
        size_bytes: manifest.size_bytes,
        sha256: manifest.sha256.clone(),
        installed: root.is_some_and(|root| or_ai::model_artifact_present(root, manifest)),
    }
}

/// Every optional local AI model the app can install from a file, with status.
pub fn ai_models() -> AiModelCatalogView {
    let root = crate::model_store_directory();
    let mut models = Vec::new();
    for manifest in or_ai::matting_models() {
        if let Some((manifest, task, label, summary)) = manifest_for(&manifest.model_id) {
            models.push(model_view(&manifest, task, label, summary, root.as_deref()));
        }
    }
    let beat = or_ai::beat_model();
    if let Some((manifest, task, label, summary)) = manifest_for(&beat.model_id) {
        models.push(model_view(&manifest, task, label, summary, root.as_deref()));
    }
    AiModelCatalogView {
        store_root: root
            .map(|path| path.display().to_string())
            .unwrap_or_default(),
        models,
    }
}

/// JSON shape shared by the Web surface and its browser client.
pub fn ai_models_json() -> serde_json::Value {
    let catalog = ai_models();
    serde_json::json!({
        "store_root": catalog.store_root,
        "models": catalog
            .models
            .into_iter()
            .map(|model| serde_json::json!({
                "model_id": model.model_id,
                "label": model.label,
                "task": model.task,
                "task_label": model.task_label,
                "summary": model.summary,
                "license": model.license,
                "provenance": model.provenance,
                "source": model.source,
                "size_bytes": model.size_bytes,
                "sha256": model.sha256,
                "installed": model.installed,
                "downloadable": is_direct_file_url(&model.source),
            }))
            .collect::<Vec<_>>(),
    })
}

pub fn model_action_json(result: AiModelActionResult) -> serde_json::Value {
    serde_json::json!({
        "ok": result.ok,
        "model_id": result.model_id,
        "installed": result.installed,
        "code": result.code,
        "message": result.message,
    })
}

/// Installs one model from a local file, checking its pinned size and digest.
pub fn install_ai_model(model_id: String, source_path: String) -> AiModelActionResult {
    let Some((manifest, _, _, _)) = manifest_for(&model_id) else {
        return failure(
            &model_id,
            "UNKNOWN_AI_MODEL",
            format!("no local AI model is named {model_id}"),
        );
    };
    let Some(root) = crate::model_store_directory() else {
        return failure(
            &model_id,
            "MODEL_STORE_UNAVAILABLE",
            "this host has no managed model folder",
        );
    };
    if or_ai::model_artifact_present(&root, &manifest) {
        return AiModelActionResult {
            ok: true,
            model_id,
            installed: true,
            code: String::new(),
            message: "The model is already installed.".to_owned(),
        };
    }
    let file = match File::open(&source_path) {
        Ok(file) => file,
        Err(error) => {
            return failure(
                &model_id,
                "MODEL_FILE_UNREADABLE",
                format!("the selected file could not be opened: {error}"),
            );
        }
    };
    match or_ai::install_verified_model(&root, &manifest, file, || false) {
        Ok(installed) => AiModelActionResult {
            ok: true,
            model_id,
            installed: true,
            code: String::new(),
            message: format!(
                "Installed {} to {}",
                installed.model_id,
                installed.path.display()
            ),
        },
        Err(error) => failure(
            &model_id,
            "MODEL_INSTALL_FAILED",
            format!("the file was not accepted as {model_id}: {error}"),
        ),
    }
}

/// Removes one installed model from the managed model store.
pub fn remove_ai_model(model_id: String) -> AiModelActionResult {
    let Some((manifest, _, _, _)) = manifest_for(&model_id) else {
        return failure(
            &model_id,
            "UNKNOWN_AI_MODEL",
            format!("no local AI model is named {model_id}"),
        );
    };
    let Some(root) = crate::model_store_directory() else {
        return failure(
            &model_id,
            "MODEL_STORE_UNAVAILABLE",
            "this host has no managed model folder",
        );
    };
    if !or_ai::model_artifact_present(&root, &manifest) {
        return failure(
            &model_id,
            "MODEL_NOT_INSTALLED",
            format!("{model_id} is not installed"),
        );
    }
    match or_ai::remove_installed_model(&root, &manifest) {
        Ok(()) => AiModelActionResult {
            ok: true,
            model_id,
            installed: false,
            code: String::new(),
            message: "The model was removed.".to_owned(),
        },
        Err(error) => failure(
            &model_id,
            "MODEL_REMOVE_FAILED",
            format!("the model could not be removed: {error}"),
        ),
    }
}

/// Downloads one model whose catalog `source` is a direct file URL, verifies it
/// and installs it into the managed store.
///
/// The download goes to a temporary file and then through [`install_ai_model`],
/// which is the same size + SHA-256 verification and atomic install the
/// "Install from file…" path uses. A model whose `source` is not a file URL (the
/// beat model's project page) is refused with a pointer to the file flow.
pub fn download_ai_model(model_id: String) -> AiModelActionResult {
    let Some((manifest, _, _, _)) = manifest_for(&model_id) else {
        return failure(
            &model_id,
            "UNKNOWN_AI_MODEL",
            format!("no local AI model is named {model_id}"),
        );
    };
    if !is_direct_file_url(&manifest.source) {
        return failure(
            &model_id,
            "MODEL_NOT_DOWNLOADABLE",
            format!(
                "{model_id} has no direct download link in the catalog; download it from {} and use Install from file…",
                manifest.source
            ),
        );
    }
    let Some(root) = crate::model_store_directory() else {
        return failure(
            &model_id,
            "MODEL_STORE_UNAVAILABLE",
            "this host has no managed model folder",
        );
    };
    if or_ai::model_artifact_present(&root, &manifest) {
        return AiModelActionResult {
            ok: true,
            model_id,
            installed: true,
            code: String::new(),
            message: "The model is already installed.".to_owned(),
        };
    }
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|value| value.as_nanos())
        .unwrap_or(0);
    // Stage the download beside the managed model folder, not in the OS temp
    // directory: a matting model can be ~180 MB, `/tmp` is a small tmpfs on many
    // Linux hosts, and the model has to land on the model volume anyway. The
    // verified install copies it into a staging file inside `root`; this
    // download buffer is removed on every path below (success or error).
    if let Err(error) = std::fs::create_dir_all(&root) {
        return failure(
            &model_id,
            "MODEL_STORE_UNAVAILABLE",
            &format!("the model folder could not be created: {error}"),
        );
    }
    let temporary = root.join(format!(
        ".or-ai-model-{model_id}-{}-{stamp}.download",
        std::process::id()
    ));
    let downloaded = crate::api::web_surface::runtime_setup::curl_to_file(
        &manifest.source,
        &temporary,
        "MODEL_DOWNLOAD_FAILED",
    );
    if let Err(error) = downloaded {
        let _ = std::fs::remove_file(&temporary);
        return failure(&model_id, &error.code, error.message);
    }
    let result = install_ai_model(model_id.clone(), temporary.to_string_lossy().into_owned());
    let _ = std::fs::remove_file(&temporary);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_file_urls_count_as_directly_downloadable() {
        assert!(is_direct_file_url(
            "https://github.com/danielgatis/rembg/releases/download/v0.0.0/u2netp.onnx"
        ));
        assert!(is_direct_file_url(
            "https://github.com/danielgatis/rembg/releases/download/v0.0.0/isnet-general-use.onnx"
        ));
        assert!(is_direct_file_url(
            "https://example.invalid/model.bin?raw=1"
        ));
        // The beat model's catalog source is the project page, not a file.
        assert!(!is_direct_file_url("https://github.com/CPJKU/beat_this"));
        assert!(!is_direct_file_url("http://example.invalid/model.onnx"));
        assert!(!is_direct_file_url("file:///tmp/model.onnx"));
        assert!(!is_direct_file_url(""));
    }

    #[test]
    fn the_catalog_marks_matting_models_downloadable_and_beats_not() {
        let catalog = ai_models_json();
        let models = catalog["models"].as_array().expect("models");
        let by_id = |id: &str| {
            models
                .iter()
                .find(|model| model["model_id"] == id)
                .unwrap_or_else(|| panic!("model {id} in the catalog"))
        };
        assert_eq!(by_id("u2netp")["downloadable"], true);
        assert_eq!(by_id("isnet-general")["downloadable"], true);
        assert_eq!(by_id("beat-this-small0")["downloadable"], false);
    }

    #[test]
    fn a_model_without_a_direct_source_is_refused_by_download_with_a_pointer() {
        let result = download_ai_model("beat-this-small0".to_owned());
        assert!(!result.ok);
        assert_eq!(result.code, "MODEL_NOT_DOWNLOADABLE");
        assert!(
            result.message.contains("Install from file"),
            "{}",
            result.message
        );
        let unknown = download_ai_model("not-a-model".to_owned());
        assert_eq!(unknown.code, "UNKNOWN_AI_MODEL");
    }
}
