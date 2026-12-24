//! Host-owned ACP harness preferences shared with the embedded web server.
//!
//! The Rust core owns `assistant/host-workspace.v1.json`; both the desktop
//! Assistant settings dialog and the remote web API read and write it through
//! these two functions so Auto-detect cannot overwrite a saved choice.

/// Reads the persisted host assistant preferences as a JSON object string.
pub fn assistant_host_preferences() -> Result<String, String> {
    Ok(or_web::host_preferences().to_string())
}

/// Persists the chosen ACP harness kind and optional custom command path.
pub fn set_assistant_host_harness(kind: &str, path: &str) -> Result<String, String> {
    or_web::set_host_harness_preferences(kind, path)
        .map(|value| value.to_string())
        .map_err(|error| format!("{}: {}", error.code, error.message))
}
