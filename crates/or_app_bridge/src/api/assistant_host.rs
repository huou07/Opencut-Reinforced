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

use std::sync::Mutex;

use or_web::AssistantTarget;
use serde_json::{Value, json};

/// The live project target the desktop window last reported to the shared
/// assistant service. The browser path reads this from the project workspace;
/// the desktop bridge sets it here before each call.
static TARGET: Mutex<Option<AssistantTarget>> = Mutex::new(None);

fn target() -> Option<AssistantTarget> {
    TARGET.lock().ok().and_then(|slot| slot.clone())
}

fn reply_error(error: or_web::FrameError) -> String {
    format!("{}\u{1f}{}", error.code, error.message)
}

fn ok_json(value: Value) -> Result<String, String> {
    Ok(value.to_string())
}

fn parse_body(body: &str) -> Value {
    if body.trim().is_empty() {
        return json!({});
    }
    serde_json::from_str(body).unwrap_or_else(|_| json!({}))
}

fn query_param(query: &str, key: &str) -> Option<String> {
    for pair in query.split('&') {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        if name == key {
            return Some(
                value
                    .replace('+', " ")
                    .replace("%20", " ")
                    .trim()
                    .to_owned(),
            );
        }
    }
    None
}

/// Records the project the desktop window is editing so host-backed Assistant
/// calls target the same live project (the one handle in RAM).
pub fn assistant_host_set_target(
    descriptor_path: String,
    project_path: String,
    project_name: String,
) -> Result<(), String> {
    crate::platform::install_active_platform();
    let target = AssistantTarget {
        descriptor_path: if descriptor_path.trim().is_empty() {
            None
        } else {
            Some(std::path::PathBuf::from(descriptor_path))
        },
        project_path: if project_path.trim().is_empty() {
            None
        } else {
            Some(std::path::PathBuf::from(project_path))
        },
        project_name,
    };
    let mut slot = TARGET
        .lock()
        .map_err(|_| "the assistant target is unavailable".to_owned())?;
    *slot = Some(target);
    Ok(())
}

/// Reads one assistant route for the desktop UI through the shared service.
pub fn assistant_host_get(path: String) -> Result<String, String> {
    crate::platform::install_active_platform();
    let service = or_web::shared_assistant_service();
    let (route, query) = match path.split_once('?') {
        Some((route, query)) => (route, query),
        None => (path.as_str(), ""),
    };
    match route {
        "/api/assistant/status" => ok_json(service.status(target().as_ref())),
        "/api/assistant/sessions" => ok_json(service.sessions()),
        "/api/assistant/events" => {
            let after = query_param(query, "after")
                .and_then(|value| value.parse::<u64>().ok())
                .unwrap_or(0);
            let session_id = query_param(query, "session_id").filter(|value| !value.is_empty());
            let history =
                query_param(query, "history").is_some_and(|value| value == "1" || value == "true");
            ok_json(service.events_with(after, session_id.as_deref(), history))
        }
        _ => Err(format!("WEB_NOT_FOUND\u{1f}no route answers {route}")),
    }
}

/// Applies one assistant mutation for the desktop UI through the shared service.
pub fn assistant_host_post(path: String, body: String) -> Result<String, String> {
    crate::platform::install_active_platform();
    let service = or_web::shared_assistant_service();
    let body = parse_body(&body);
    let harness_kind = body
        .get("harness_kind")
        .and_then(Value::as_str)
        .or_else(|| body.get("harness").and_then(Value::as_str));
    let harness_path = body.get("harness_path").and_then(Value::as_str);
    let session_id = body
        .get("session_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let result = match path.as_str() {
        "/api/assistant/connect" => service.connect(target(), harness_kind, harness_path),
        "/api/assistant/install-adapter" => {
            let Some(kind) = harness_kind.or_else(|| body.get("kind").and_then(Value::as_str))
            else {
                return Err(
                    "ASSISTANT_ADAPTER_KIND_MISSING\u{1f}the harness kind to install is missing"
                        .to_owned(),
                );
            };
            let connect = body
                .get("connect")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let answer = service.install_adapter(target(), kind, connect);
            if answer.get("ok").and_then(Value::as_bool) == Some(true) {
                return Ok(answer.to_string());
            }
            let code = answer
                .get("code")
                .and_then(Value::as_str)
                .unwrap_or("ASSISTANT_ADAPTER_INSTALL_FAILED");
            let message = answer
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("the ACP adapter could not be installed");
            return Err(format!("{code}\u{1f}{message}"));
        }
        "/api/assistant/workspace" => {
            let mode = body.get("mode").and_then(Value::as_str).unwrap_or("agent");
            let workspace_path = body.get("path").and_then(Value::as_str).unwrap_or("");
            service.set_workspace(target(), harness_kind, harness_path, mode, workspace_path)
        }
        "/api/assistant/prompt" => {
            let Some(text) = body.get("text").and_then(Value::as_str) else {
                return Err("ASSISTANT_PROMPT_MISSING\u{1f}the prompt text is missing".to_owned());
            };
            if text.trim().is_empty() {
                return Err("ASSISTANT_PROMPT_EMPTY\u{1f}the prompt text is empty".to_owned());
            }
            service.prompt(target(), text, session_id)
        }
        "/api/assistant/new-session" => service.new_session(target()),
        "/api/assistant/sessions/select" => {
            let Some(id) = session_id else {
                return Err(
                    "ASSISTANT_SESSION_ID_MISSING\u{1f}selecting a session needs its session_id"
                        .to_owned(),
                );
            };
            service.select_session(id)
        }
        "/api/assistant/sessions/rename" => {
            let Some(name) = body.get("name").and_then(Value::as_str) else {
                return Err(
                    "ASSISTANT_SESSION_NAME_INVALID\u{1f}renaming a session needs a name"
                        .to_owned(),
                );
            };
            service.rename_session(session_id, name)
        }
        "/api/assistant/sessions/delete" => service.delete_session(session_id),
        "/api/assistant/cancel" => service.cancel(session_id),
        "/api/assistant/permission" => {
            let Some(request_id) = body.get("request_id") else {
                return Err(
                    "ASSISTANT_PERMISSION_REQUEST_MISSING\u{1f}the permission request id is missing"
                        .to_owned(),
                );
            };
            let option_id = body.get("option_id").and_then(Value::as_str);
            service.answer_permission(request_id, option_id, session_id)
        }
        "/api/assistant/close-session" => service.close_session(session_id),
        "/api/assistant/config" => {
            let Some(config_id) = body.get("config_id").and_then(Value::as_str) else {
                return Err(
                    "ASSISTANT_CONFIG_MISSING\u{1f}the configuration id is missing".to_owned(),
                );
            };
            let Some(value) = body.get("value").and_then(Value::as_str) else {
                return Err(
                    "ASSISTANT_CONFIG_VALUE_MISSING\u{1f}the configuration value is missing"
                        .to_owned(),
                );
            };
            service.set_config(config_id, value, session_id)
        }
        "/api/assistant/disconnect" => Ok(service.disconnect()),
        _ => return Err(format!("WEB_NOT_FOUND\u{1f}no route answers {path}")),
    };
    result.map(|value| value.to_string()).map_err(reply_error)
}
