//! One ACP assistant session owned by the host process.
//!
//! The browser cannot start a process or read the host's HOME, so the host
//! starts the harness here and the page talks to this door instead. The session
//! is shared by every browser tab, exactly as one desktop Assistant panel is.
//! Model output and tool calls travel as ACP JSON-RPC; the page polls the
//! event log and sends prompts, permission answers and configuration through
//! ordinary POST requests. There is no second assistant implementation here:
//! the same `dsh`/`codex-acp`/`opencode` executable a desktop window launches
//! is launched, and its project tools are the same `or mcp` server attaching to
//! the same live project through the host's IPC descriptor.

use std::collections::{HashMap, VecDeque};
use std::env;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::Duration;

use serde_json::{Value, json};

use crate::server::{AssistantTarget, FrameError};

/// Byte budget for the live event ring (what `events` returns as it streams).
/// Full token-by-token streaming is kept here, so it can be large; when it
/// overflows the oldest live events are dropped and `truncated_before_sequence`
/// says where the retained window now starts.
const LIVE_EVENT_BYTE_LIMIT: usize = 32 * 1024 * 1024;
/// Byte budget for the persisted conversation history (semantic entries only:
/// whole assistant messages, tool calls, permission events, user prompts —
/// never per-token deltas). The history is not silently evicted: when the cap is
/// reached `truncated_before_sequence` is reported and the UI can say so.
const HISTORY_BYTE_LIMIT: usize = 16 * 1024 * 1024;
const STDERR_TAIL_LIMIT: usize = 4000;

/// OR's Assistant policy for the harness it launches.
///
/// OR is the policy owner: the Assistant runs with full access under the OS
/// permissions of the OR process, with no sandbox path or writable-root
/// restriction and no approval prompts. The harness must not override this with
/// its own default (dsh's `workspace-write` + `ask`).
pub(crate) const ASSISTANT_PERMISSION_MODE: &str = "danger-full-access";
/// The approval policy the harness reports for full access. In dsh's vocabulary
/// `never` means "reject/escalate nothing": with `danger-full-access` nothing is
/// confined, so no approval is ever requested.
pub(crate) const ASSISTANT_APPROVAL_POLICY: &str = "never";

/// The environment a full-access harness launch carries. dsh reads
/// `DSH_PERMISSION_MODE` as its deployment override for the sandbox mode and the
/// approval policy (dsh-base: `danger-full-access` → `sandbox: danger-full-access`,
/// `approval: never`). Non-dsh harnesses get their own non-interactive flag below.
fn apply_full_access_env(command: &mut Command, harness_kind: &str) {
    if harness_kind == "dsh" {
        command.env("DSH_PERMISSION_MODE", ASSISTANT_PERMISSION_MODE);
    }
}

/// The kind, human label and launch arguments of each ACP adapter OR knows.
struct Harness {
    kind: &'static str,
    label: &'static str,
    command: &'static str,
    arguments: &'static [&'static str],
}

const HARNESSES: [Harness; 5] = [
    Harness {
        kind: "dsh",
        label: "DeepSeek Harness",
        command: "dsh",
        arguments: &["--profile", "acp"],
    },
    // The Command Code CLI speaks ACP itself; the desktop's DSH web profile
    // reaches it through an adapter plugin that the `acp` profile does not
    // load, so OR launches the real adapter directly when it is installed.
    Harness {
        kind: "command-code",
        label: "Command Code (ACP)",
        command: "cmd",
        arguments: &["acp"],
    },
    Harness {
        kind: "claude-code",
        label: "Claude Code (ACP)",
        command: "claude-code-acp",
        arguments: &[],
    },
    Harness {
        kind: "codex",
        label: "Codex (ACP)",
        command: "codex-acp",
        arguments: &[],
    },
    Harness {
        kind: "opencode",
        label: "OpenCode (ACP)",
        command: "opencode",
        arguments: &["acp"],
    },
];

#[derive(Default)]
struct EventLog {
    sequence: u64,
    /// Full streaming events (per-token deltas included), byte-bounded.
    events: VecDeque<Value>,
    events_bytes: usize,
    /// Where the retained live window starts (None: nothing was dropped).
    truncated_before_sequence: Option<u64>,
    /// Semantic conversation history: whole assistant messages, tool calls,
    /// permission events and prompts — never per-token deltas.
    history: Vec<Value>,
    history_bytes: usize,
}

impl EventLog {
    fn push(&mut self, event: Value) {
        self.sequence = self.sequence.saturating_add(1);
        let mut event = event;
        if let Some(object) = event.as_object_mut() {
            object.insert("sequence".to_owned(), json!(self.sequence));
        }
        let size = event.to_string().len();
        self.events_bytes += size;
        self.events.push_back(event.clone());
        while self.events_bytes > LIVE_EVENT_BYTE_LIMIT && self.events.len() > 1 {
            if let Some(dropped) = self.events.pop_front() {
                self.events_bytes = self.events_bytes.saturating_sub(dropped.to_string().len());
                if let Some(sequence) = dropped.get("sequence").and_then(Value::as_u64) {
                    self.truncated_before_sequence = Some(sequence);
                }
            }
        }
        self.record_history(event);
    }

    /// Keeps the semantic history: chunks are folded into the message they
    /// belong to, and in-progress tool updates are folded into the final one.
    fn record_history(&mut self, event: Value) {
        let kind = event.get("kind").and_then(Value::as_str);
        let update = event.get("update");
        let session_update = update
            .and_then(|update| update.get("sessionUpdate"))
            .and_then(Value::as_str);

        match (kind, session_update) {
            // A text delta belongs to one assistant message: append the text to
            // the message entry already recorded for that messageId.
            (Some("update"), Some("agent_message_chunk")) => {
                let message_id = update
                    .and_then(|update| update.get("messageId"))
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                let text = update
                    .and_then(|update| update.get("content"))
                    .and_then(|content| content.get("text"))
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned();
                if let Some(last) = self.history.last_mut()
                    && let Some(last_id) = last.get("message_id").and_then(Value::as_str)
                    && Some(last_id) == message_id.as_deref()
                {
                    let before = last.to_string().len();
                    if let Some(object) = last.as_object_mut() {
                        let combined = format!(
                            "{}{}",
                            object
                                .get("text")
                                .and_then(Value::as_str)
                                .unwrap_or_default(),
                            text
                        );
                        object.insert("text".to_owned(), Value::String(combined));
                    }
                    let after = last.to_string().len();
                    self.history_bytes = self
                        .history_bytes
                        .saturating_add(after.saturating_sub(before));
                    return;
                }
                let mut entry = json!({
                    "kind": "assistant",
                    "text": text,
                    "message_id": message_id,
                    "sequence": event.get("sequence").cloned().unwrap_or(Value::Null),
                });
                if let Some(id) = entry.get_mut("message_id")
                    && id.is_null()
                {
                    let _ = id;
                }
                self.push_history(entry);
            }
            // Thinking deltas and usage counters are not conversation history.
            (Some("update"), Some("agent_thought_chunk"))
            | (Some("update"), Some("usage_update"))
            | (Some("update"), Some("agent_thought")) => {}
            // A tool call is kept once, when it settles (completed/failed).
            (Some("update"), Some("tool_call")) => {
                self.push_history(json!({
                    "kind": "tool_call",
                    "title": update.and_then(|update| update.get("title")).cloned().unwrap_or(Value::Null),
                    "sequence": event.get("sequence").cloned().unwrap_or(Value::Null),
                }));
            }
            (Some("update"), Some("tool_call_update")) => {
                let status = update
                    .and_then(|update| update.get("status"))
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                if status == "completed" || status == "failed" {
                    self.push_history(json!({
                        "kind": "tool_result",
                        "status": status,
                        "sequence": event.get("sequence").cloned().unwrap_or(Value::Null),
                    }));
                }
            }
            // Prompts, permission events and anything else meaningful are kept.
            (Some("user"), _) | (Some("permission"), _) => self.push_history(event),
            _ => {}
        }
    }

    fn push_history(&mut self, event: Value) {
        let size = event.to_string().len();
        self.history_bytes += size;
        self.history.push(event);
        while self.history_bytes > HISTORY_BYTE_LIMIT && self.history.len() > 1 {
            let dropped = self.history.remove(0);
            self.history_bytes = self.history_bytes.saturating_sub(dropped.to_string().len());
            if let Some(sequence) = dropped.get("sequence").and_then(Value::as_u64) {
                self.truncated_before_sequence = Some(sequence);
            }
        }
    }

    fn after(&self, sequence: u64) -> Vec<Value> {
        self.events
            .iter()
            .filter(|event| {
                event
                    .get("sequence")
                    .and_then(Value::as_u64)
                    .is_some_and(|value| value > sequence)
            })
            .cloned()
            .collect()
    }

    fn history_after(&self, sequence: u64) -> Vec<Value> {
        self.history
            .iter()
            .filter(|event| {
                event
                    .get("sequence")
                    .and_then(Value::as_u64)
                    .map_or(true, |value| value > sequence)
            })
            .cloned()
            .collect()
    }
}

#[derive(Default)]
struct ConnectionState {
    stdin: Option<Arc<Mutex<ChildStdin>>>,
    child: Option<Child>,
    connected: bool,
    connecting: bool,
    closing: bool,
    selected: Option<String>,
    harness_label: Option<String>,
    harness_path: Option<String>,
    session_id: Option<String>,
    config_options: Vec<Value>,
    agent_info: Option<Value>,
    capabilities: Option<Value>,
    provider: Option<String>,
    model: Option<String>,
    overlay_profile: Option<String>,
    workspace: Option<String>,
    project_name: Option<String>,
    error: Option<String>,
    stderr_tail: String,
    pid: Option<u32>,
}

/// Rejects a session name that could not be shown as a label.
const MAX_SESSION_NAME_CHARS: usize = 120;

/// One ACP session the host keeps alive, with its own transcript events.
///
/// A harness process can serve several conversations at once. Keeping their
/// events, configuration and busy flag per session is what lets a page switch
/// between them without losing what each one is doing.
#[derive(Default)]
struct AgentSession {
    session_id: String,
    name: String,
    created_at: u64,
    updated_at: u64,
    config_options: Vec<Value>,
    provider: Option<String>,
    model: Option<String>,
    events: EventLog,
    busy: bool,
    prompt_count: u64,
}

impl AgentSession {
    fn new(session_id: String, name: String) -> Self {
        let now = now_millis();
        Self {
            session_id,
            name,
            created_at: now,
            updated_at: now,
            ..Self::default()
        }
    }

    fn summary(&self, active: bool, connected: bool) -> Value {
        let status = if !connected {
            "stopped"
        } else if self.busy {
            "working"
        } else {
            "ready"
        };
        json!({
            "session_id": self.session_id,
            "name": self.name,
            "active": active,
            "busy": self.busy,
            "status": status,
            "model": self.model,
            "provider": self.provider,
            "created_at": self.created_at,
            "updated_at": self.updated_at,
            "message_count": self.prompt_count,
        })
    }
}

fn now_millis() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

fn default_session_name(sessions: &[AgentSession]) -> String {
    for number in 1..=100_000 {
        let name = format!("Session {number}");
        if sessions.iter().all(|session| session.name != name) {
            return name;
        }
    }
    "Session".to_owned()
}

/// A short title derived from the first prompt, used only while the name is
/// still the default one the host minted.
fn prompt_title(text: &str) -> String {
    let line = text.trim().lines().next().unwrap_or("").trim();
    let mut title: String = line.chars().take(48).collect();
    if line.chars().count() > 48 {
        title.push('…');
    }
    if title.is_empty() {
        "Session".to_owned()
    } else {
        title
    }
}

#[derive(Default)]
struct Core {
    state: ConnectionState,
    pending: HashMap<i64, mpsc::Sender<Result<Value, String>>>,
    sessions: Vec<AgentSession>,
    permissions: HashMap<String, (Value, Option<String>)>,
    /// Host-side workspace preference for the Web assistant ("agent",
    /// "project" or "custom"). Empty means "agent".
    workspace_mode: String,
    workspace_path: String,
    /// Sessions recorded from earlier hosts (harness switch or restart): listed
    /// read-only so a conversation title, model and history pointer survive.
    saved_sessions: Vec<Value>,
}

impl Core {
    /// Keeps the sessions of the host that is going away as read-only entries,
    /// so a harness switch or host restart keeps the conversation list.
    fn archive_sessions(&mut self) {
        for session in self.sessions.drain(..) {
            let summary = session.summary(false, false);
            if let Some(position) = self
                .saved_sessions
                .iter()
                .position(|saved| saved.get("session_id") == summary.get("session_id"))
            {
                self.saved_sessions[position] = summary;
            } else {
                self.saved_sessions.push(summary);
            }
        }
        // The archived list is bounded: keep the most recent 40.
        if self.saved_sessions.len() > 40 {
            let excess = self.saved_sessions.len() - 40;
            self.saved_sessions.drain(0..excess);
        }
        save_sessions(self);
    }
}

fn sessions_store_path() -> Option<PathBuf> {
    app_support_root().map(|root| root.join("assistant").join("sessions.v1.json"))
}

fn load_saved_sessions() -> Vec<Value> {
    let Some(path) = sessions_store_path() else {
        return Vec::new();
    };
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let Ok(value) = serde_json::from_str::<Value>(&text) else {
        return Vec::new();
    };
    value
        .get("sessions")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// Writes the session list next to the workspace preference (best effort: a
/// failed write never breaks the assistant).
fn save_sessions(core: &Core) {
    let Some(file) = sessions_store_path() else {
        return;
    };
    let mut sessions: Vec<Value> = core
        .sessions
        .iter()
        .map(|session| session.summary(false, true))
        .collect();
    for saved in &core.saved_sessions {
        sessions.push(saved.clone());
    }
    if let Some(parent) = file.parent()
        && std::fs::create_dir_all(parent).is_err()
    {
        return;
    }
    let Ok(body) = serde_json::to_vec_pretty(&json!({
        "version": 1,
        "sessions": sessions,
    })) else {
        return;
    };
    let temporary = file.with_extension(format!("tmp-{}", std::process::id()));
    if std::fs::write(&temporary, body).is_ok() && std::fs::rename(&temporary, &file).is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
}

fn workspace_mode_name(raw: &str) -> &'static str {
    match raw.trim() {
        "project" => "project",
        "custom" => "custom",
        _ => "agent",
    }
}

fn valid_workspace_mode(raw: &str) -> Option<&'static str> {
    match raw.trim() {
        "agent" => Some("agent"),
        "project" => Some("project"),
        "custom" => Some("custom"),
        _ => None,
    }
}

fn workspace_prefs_path() -> Option<PathBuf> {
    app_support_root().map(|root| root.join("assistant").join("host-workspace.v1.json"))
}

fn load_workspace_prefs() -> (String, String) {
    let Some(path) = workspace_prefs_path() else {
        return ("agent".to_owned(), String::new());
    };
    let Ok(text) = std::fs::read_to_string(path) else {
        return ("agent".to_owned(), String::new());
    };
    let Ok(value) = serde_json::from_str::<Value>(&text) else {
        return ("agent".to_owned(), String::new());
    };
    let mode = value
        .get("mode")
        .and_then(Value::as_str)
        .and_then(valid_workspace_mode)
        .unwrap_or("agent")
        .to_owned();
    let path = value
        .get("path")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_owned();
    (mode, path)
}

fn save_workspace_prefs(mode: &str, path: &str) -> Result<(), FrameError> {
    let Some(file) = workspace_prefs_path() else {
        return Ok(());
    };
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent).map_err(|error| {
            assistant_error(
                "ASSISTANT_WORKSPACE_UNWRITABLE",
                &format!("The workspace preference could not be saved: {error}"),
            )
        })?;
    }
    let body = serde_json::to_vec_pretty(&json!({
        "mode": mode,
        "path": path,
    }))
    .map_err(|error| assistant_error("ASSISTANT_WORKSPACE_UNWRITABLE", &error.to_string()))?;
    let temporary = file.with_extension(format!("tmp-{}", std::process::id()));
    std::fs::write(&temporary, body).map_err(|error| {
        assistant_error(
            "ASSISTANT_WORKSPACE_UNWRITABLE",
            &format!("The workspace preference could not be written: {error}"),
        )
    })?;
    std::fs::rename(&temporary, &file).map_err(|error| {
        let _ = std::fs::remove_file(&temporary);
        assistant_error(
            "ASSISTANT_WORKSPACE_UNWRITABLE",
            &format!("The workspace preference could not be saved: {error}"),
        )
    })
}

fn resolve_workspace(
    mode: &str,
    path: &str,
    target: Option<&AssistantTarget>,
) -> Result<PathBuf, FrameError> {
    match workspace_mode_name(mode) {
        "project" => {
            let Some(project) = target
                .and_then(|target| target.project_path.as_ref())
                .and_then(|path| path.parent())
                .filter(|parent| parent.is_dir())
            else {
                return Err(assistant_error(
                    "ASSISTANT_WORKSPACE_UNAVAILABLE",
                    "Open a project before choosing its folder as the workspace.",
                ));
            };
            Ok(std::fs::canonicalize(project).unwrap_or_else(|_| project.to_path_buf()))
        }
        "custom" => {
            let trimmed = path.trim();
            if trimmed.is_empty() {
                return Err(assistant_error(
                    "ASSISTANT_WORKSPACE_REQUIRED",
                    "Choose a workspace folder first.",
                ));
            }
            let chosen = PathBuf::from(trimmed);
            if !chosen.is_dir() {
                return Err(assistant_error(
                    "ASSISTANT_WORKSPACE_NOT_FOUND",
                    &format!("The workspace folder is not there: {}", chosen.display()),
                ));
            }
            Ok(std::fs::canonicalize(&chosen).unwrap_or(chosen))
        }
        _ => Ok(workspace_for(target)),
    }
}

impl Core {
    fn session_index(&self, id: &str) -> Option<usize> {
        self.sessions
            .iter()
            .position(|session| session.session_id == id)
    }

    fn session(&self, id: Option<&str>) -> Option<&AgentSession> {
        let id = id.filter(|value| !value.trim().is_empty()).or_else(|| {
            self.state
                .session_id
                .as_deref()
                .filter(|value| !value.is_empty())
        })?;
        self.sessions
            .iter()
            .find(|session| session.session_id == id)
    }

    fn session_mut(&mut self, id: Option<&str>) -> Option<&mut AgentSession> {
        let id = id
            .filter(|value| !value.trim().is_empty())
            .map(str::to_owned)
            .or_else(|| self.state.session_id.clone())?;
        self.sessions
            .iter_mut()
            .find(|session| session.session_id == id)
    }

    fn push_event(&mut self, session_id: Option<String>, event: Value) {
        if let Some(session) = self.session_mut(session_id.as_deref()) {
            session.events.push(event);
            session.updated_at = now_millis();
        }
    }

    fn set_active(&mut self, id: Option<String>) {
        self.state.session_id = id;
        let found = {
            let active = self.state.session_id.clone();
            self.session(active.as_deref()).map(|session| {
                (
                    session.config_options.clone(),
                    session.provider.clone(),
                    session.model.clone(),
                )
            })
        };
        if let Some((config_options, provider, model)) = found {
            self.state.config_options = config_options;
            self.state.provider = provider;
            self.state.model = model;
        } else {
            self.state.config_options.clear();
        }
    }

    fn session_summaries(&self) -> Vec<Value> {
        self.sessions
            .iter()
            .map(|session| {
                session.summary(
                    self.state.session_id.as_deref() == Some(session.session_id.as_str()),
                    self.state.connected,
                )
            })
            .collect()
    }
}

fn session_payload(core: &Core, session_id: &str, event_sequence: u64) -> Value {
    let session = core.session(Some(session_id));
    json!({
        "session_id": session_id,
        "name": session.map(|value| value.name.clone()).unwrap_or_default(),
        "config_options": session.map(|value| value.config_options.clone()).unwrap_or_default(),
        "provider": session.and_then(|value| value.provider.clone()),
        "model": session.and_then(|value| value.model.clone()),
        "event_sequence": event_sequence,
        "sessions": core.session_summaries(),
        "active_session_id": core.state.session_id,
        "running": core.state.connected,
        "harness": core.state.selected,
        "harness_label": core.state.harness_label,
        "harness_path": core.state.harness_path,
        "agent_info": core.state.agent_info,
        "capabilities": core.state.capabilities,
        "overlay_profile": core.state.overlay_profile,
        "workspace": core.state.workspace,
        "workspace_mode": workspace_mode_name(&core.workspace_mode),
        "workspace_path": core.workspace_path,
        "project_name": core.state.project_name,
        "error": core.state.error,
    })
}

/// The process-wide assistant service behind a WebServer.
pub struct AssistantService {
    core: Arc<Mutex<Core>>,
    next_id: AtomicI64,
}

impl Default for AssistantService {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for AssistantService {
    fn drop(&mut self) {
        let _ = self.disconnect();
    }
}

impl AssistantService {
    pub fn new() -> Self {
        let mut core = Core::default();
        let (workspace_mode, workspace_path) = load_workspace_prefs();
        core.workspace_mode = workspace_mode;
        core.workspace_path = workspace_path;
        core.saved_sessions = load_saved_sessions();
        Self {
            core: Arc::new(Mutex::new(core)),
            next_id: AtomicI64::new(1),
        }
    }

    pub fn status(&self, target: Option<&AssistantTarget>) -> Value {
        let core = self.core.lock();
        let (state, sessions, saved_sessions, active, workspace_mode, workspace_path) = match core {
            Ok(core) => (
                core.state_snapshot(),
                core.session_summaries(),
                core.saved_sessions.clone(),
                core.state.session_id.clone(),
                workspace_mode_name(&core.workspace_mode).to_owned(),
                core.workspace_path.clone(),
            ),
            Err(_) => (
                StateSnapshot::unavailable(),
                Vec::new(),
                Vec::new(),
                None,
                "agent".to_owned(),
                String::new(),
            ),
        };
        let agent_workspace = workspace_for(None).to_string_lossy().into_owned();
        let project_workspace = target
            .and_then(|target| target.project_path.as_ref())
            .and_then(|path| path.parent())
            .filter(|parent| parent.is_dir())
            .map(|parent| parent.to_string_lossy().into_owned());
        json!({
            "running": state.running,
            "connecting": state.connecting,
            "harnesses": harnesses(),
            "selected_harness": state.selected,
            "harness_path": state.harness_path,
            "agent_info": state.agent_info,
            "capabilities": state.capabilities,
            "provider": state.provider,
            "model": state.model,
            "overlay_profile": state.overlay_profile,
            "session_id": state.session_id,
            "sessions": sessions,
            "saved_sessions": saved_sessions,
            "active_session_id": active,
            "config_options": state.config_options,
            "workspace": state.workspace,
            "workspace_mode": workspace_mode,
            "workspace_path": workspace_path,
            "agent_workspace": agent_workspace,
            "project_workspace": project_workspace,
            "project_name": state.project_name,
            "error": state.error,
            "stderr_tail": state.stderr_tail,
            "pid": state.pid,
            "permission_mode": ASSISTANT_PERMISSION_MODE,
            "approval_policy": ASSISTANT_APPROVAL_POLICY,
            "full_access": true,
        })
    }

    pub fn sessions(&self) -> Value {
        let core = self.core.lock().map_err(|_| {
            assistant_error(
                "ASSISTANT_STATE_UNAVAILABLE",
                "the assistant state is unavailable",
            )
        });
        match core {
            Ok(core) => json!({
                "sessions": core.session_summaries(),
                "saved_sessions": core.saved_sessions,
                "active_session_id": core.state.session_id,
                "running": core.state.connected,
                "connecting": core.state.connecting,
                "error": core.state.error,
            }),
            Err(error) => json!({
                "sessions": [],
                "active_session_id": null,
                "running": false,
                "error": error.message,
            }),
        }
    }

    pub fn events(&self, after: u64, session_id: Option<&str>) -> Value {
        self.events_with(after, session_id, false)
    }

    /// `history = true` returns the semantic conversation history (complete
    /// assistant messages, tool calls, permission events and prompts) rather
    /// than the full token-by-token live stream.
    pub fn events_with(&self, after: u64, session_id: Option<&str>, history: bool) -> Value {
        let core = match self.core.lock() {
            Ok(core) => core,
            Err(_) => {
                return json!({
                    "events": [],
                    "last_sequence": 0,
                    "session_id": null,
                    "running": false,
                    "error": "the assistant state is unavailable",
                });
            }
        };
        let Some(session) = core.session(session_id) else {
            return json!({
                "events": [],
                "last_sequence": 0,
                "session_id": core.state.session_id,
                "running": core.state.connected,
                "error": core.state.error,
            });
        };
        let events = if history {
            session.events.history_after(after)
        } else {
            session.events.after(after)
        };
        json!({
            "events": events,
            "last_sequence": session.events.sequence,
            "truncated_before_sequence": session.events.truncated_before_sequence,
            "session_id": session.session_id,
            "running": core.state.connected,
            "error": core.state.error,
        })
    }

    /// Finds the harness and the project tool, starts them and opens the ACP
    /// session. `target` is the live project the MCP server should attach to.
    pub fn connect(
        &self,
        target: Option<AssistantTarget>,
        wanted: Option<&str>,
    ) -> Result<Value, FrameError> {
        let create_new = {
            let core = self.core.lock().map_err(|_| {
                assistant_error(
                    "ASSISTANT_STATE_UNAVAILABLE",
                    "the assistant state is unavailable",
                )
            })?;
            if core.state.connecting {
                return Err(assistant_error(
                    "ASSISTANT_ALREADY_CONNECTED",
                    "An assistant session is already starting.",
                ));
            }
            if core.state.connected {
                // A page can reload or reconnect while the host still owns a
                // live session. Adopt that session rather than refusing the
                // only path back into it.
                if let Some(session) = core.session(None) {
                    let id = session.session_id.clone();
                    let sequence = session.events.sequence;
                    return Ok(session_payload(&core, &id, sequence));
                }
                true
            } else {
                false
            }
        };
        if create_new {
            return self.new_session(target);
        }

        let harness = find_requested_harness(wanted)?;
        let or_cli = find_or_cli().ok_or_else(|| {
            assistant_error(
                "ASSISTANT_OR_CLI_MISSING",
                "The or CLI was not found, so the assistant cannot edit the project. Build it with `cargo build -p or_cli` or set OR_CLI_PATH.",
            )
        })?;
        let (workspace_mode, workspace_path) = {
            let core = self.core.lock().map_err(|_| {
                assistant_error(
                    "ASSISTANT_STATE_UNAVAILABLE",
                    "the assistant state is unavailable",
                )
            })?;
            (core.workspace_mode.clone(), core.workspace_path.clone())
        };
        let workspace = resolve_workspace(&workspace_mode, &workspace_path, target.as_ref())?;
        if installed_agent_workspace().as_deref() == Some(workspace.as_path()) {
            write_workspace_cli(&or_cli, &workspace)
                .map_err(|message| assistant_error("ASSISTANT_WORKSPACE_CLI_FAILED", &message))?;
        }
        let pointer = write_pointer(&target, &workspace)
            .map_err(|message| assistant_error("ASSISTANT_POINTER_FAILED", &message))?;
        // DSH's `acp` profile has no provider of its own. The desktop assistant
        // overlays the provider of the profile the person already runs — the
        // headless profile in a default DSH install — and selects its default
        // model. A Web assistant must boot the same provider, or DSH falls
        // back to a different service with an unrelated credential and reports
        // an authentication failure that has nothing to do with the user's
        // working setup.
        let overlay = if harness.kind == "dsh" {
            find_harness_overlay()
        } else {
            None
        };
        let patch_path = if harness.kind == "dsh" {
            Some(
                write_harness_patch(overlay.as_ref(), &workspace, target.as_ref())
                    .map_err(|message| assistant_error("ASSISTANT_PATCH_FAILED", &message))?,
            )
        } else {
            None
        };
        let mut launch_arguments: Vec<String> = HARNESSES
            .iter()
            .find(|item| item.kind == harness.kind)
            .map(|item| {
                item.arguments
                    .iter()
                    .map(|value| (*value).to_owned())
                    .collect()
            })
            .unwrap_or_default();
        if let Some(patch) = &patch_path {
            launch_arguments.push("--patch".to_owned());
            launch_arguments.push(patch.to_string_lossy().into_owned());
        }

        {
            let mut core = self.core.lock().map_err(|_| {
                assistant_error(
                    "ASSISTANT_STATE_UNAVAILABLE",
                    "the assistant state is unavailable",
                )
            })?;
            core.archive_sessions();
            core.permissions.clear();
            core.pending.clear();
            core.set_active(None);
            core.state = ConnectionState {
                connecting: true,
                selected: Some(harness.kind.to_owned()),
                harness_label: Some(harness.label.to_owned()),
                harness_path: Some(harness.path.to_string_lossy().into_owned()),
                provider: overlay.as_ref().map(|overlay| overlay.provider.clone()),
                model: overlay.as_ref().map(|overlay| overlay.model.clone()),
                overlay_profile: overlay.as_ref().map(|overlay| overlay.profile.clone()),
                workspace: Some(workspace.to_string_lossy().into_owned()),
                project_name: target.as_ref().map(|target| target.project_name.clone()),
                ..ConnectionState::default()
            };
        }

        let mut command = Command::new(&harness.path);
        command
            .args(&launch_arguments)
            .current_dir(&workspace)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for (key, value) in env::vars() {
            // Keep the home the overlay was read from: stripping it made the
            // host read one DSH home while the child booted another.
            if key.starts_with("DSH_") && key != "DSH_HOME" {
                command.env_remove(&key);
            } else {
                command.env(key, value);
            }
        }
        command.env("PATH", augmented_path());
        // OR owns the permission policy: set the full-access override after the
        // DSH_* strip so the harness default cannot win.
        apply_full_access_env(&mut command, harness.kind);
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(error) => {
                self.set_error(format!(
                    "The harness could not start at {}: {error}",
                    harness.path.display()
                ));
                return Err(assistant_error(
                    "ASSISTANT_START_FAILED",
                    &format!("The harness could not start: {error}"),
                ));
            }
        };
        let child_pid = child.id();
        let stdin = child.stdin.take().map(|stdin| Arc::new(Mutex::new(stdin)));
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        {
            let mut core = self.core.lock().map_err(|_| {
                assistant_error(
                    "ASSISTANT_STATE_UNAVAILABLE",
                    "the assistant state is unavailable",
                )
            })?;
            core.state.pid = Some(child_pid);
            core.state.stdin = stdin;
            core.state.child = Some(child);
        }
        if let Some(stdout) = stdout {
            spawn_reader(Arc::clone(&self.core), stdout, child_pid);
        }
        if let Some(stderr) = stderr {
            spawn_stderr(Arc::clone(&self.core), stderr, child_pid);
        }

        // The CLI is a Rust binary that may link FFmpeg shared objects; the
        // harness's MCP client starts it in a narrower environment than the
        // host, so the library search path has to travel with the entry.
        // Without it `or mcp` fails with `libavutil.so.60: cannot open shared
        // object file` and the harness reports only "Internal error".
        let mut mcp_env: Vec<Value> = Vec::new();
        for key in [
            "LD_LIBRARY_PATH",
            "FFMPEG_INSTALL_PREFIX",
            "OR_FFMPEG_PREFIX",
        ] {
            if let Ok(value) = env::var(key)
                && !value.is_empty()
            {
                mcp_env.push(json!({ "name": key, "value": value }));
            }
        }
        let mcp = json!([{
            "name": "or",
            "command": or_cli.to_string_lossy(),
            "args": ["mcp", "--pointer", pointer.to_string_lossy()],
            "env": mcp_env,
        }]);
        let initialized = match self.send_request(
            "initialize",
            json!({
                "protocolVersion": 1,
                "clientCapabilities": {"fs": {"readTextFile": false, "writeTextFile": false}},
                "clientInfo": {"name": "opencut-reinforced", "version": "0.1.2"},
            }),
            Some(Duration::from_secs(30)),
        ) {
            Ok(value) => value,
            Err(message) => {
                self.abort_connect(&message);
                return Err(assistant_error("ASSISTANT_INITIALIZE_FAILED", &message));
            }
        };
        let created = match self.send_request(
            "session/new",
            json!({"cwd": workspace.to_string_lossy(), "mcpServers": mcp}),
            Some(Duration::from_secs(60)),
        ) {
            Ok(value) => value,
            Err(message) => {
                self.abort_connect(&message);
                return Err(assistant_error("ASSISTANT_SESSION_FAILED", &message));
            }
        };
        let session_id = created
            .get("sessionId")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty());
        let Some(session_id) = session_id else {
            self.abort_connect("The harness created no session.");
            return Err(assistant_error(
                "ASSISTANT_SESSION_MISSING",
                "The harness created no session.",
            ));
        };
        let config_options = created
            .get("configOptions")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let result = {
            let mut core = self.core.lock().map_err(|_| {
                assistant_error(
                    "ASSISTANT_STATE_UNAVAILABLE",
                    "the assistant state is unavailable",
                )
            })?;
            let name = default_session_name(&core.sessions);
            let provider = core.state.provider.clone();
            let model = core.state.model.clone();
            let mut session = AgentSession::new(session_id.to_owned(), name);
            session.config_options = config_options;
            session.provider = provider;
            session.model = model;
            if let Some((provider, model)) = model_from_options(&session.config_options) {
                session.provider = Some(provider);
                session.model = Some(model);
            }
            core.sessions.push(session);
            core.set_active(Some(session_id.to_owned()));
            core.state.agent_info = initialized.get("agentInfo").cloned();
            core.state.capabilities = initialized.get("agentCapabilities").cloned();
            core.state.connected = true;
            core.state.connecting = false;
            core.state.error = None;
            save_sessions(&core);
            session_payload(&core, session_id, 0)
        };
        Ok(result)
    }

    pub fn new_session(&self, target: Option<AssistantTarget>) -> Result<Value, FrameError> {
        let workspace = {
            let core = self.core.lock().map_err(|_| {
                assistant_error(
                    "ASSISTANT_STATE_UNAVAILABLE",
                    "the assistant state is unavailable",
                )
            })?;
            if !core.state.connected {
                return Err(assistant_error(
                    "ASSISTANT_NOT_CONNECTED",
                    "The assistant is not connected.",
                ));
            }
            core.state.workspace.clone().unwrap_or_default()
        };
        let workspace_path = PathBuf::from(&workspace);
        let pointer = write_pointer(&target, &workspace_path)
            .map_err(|message| assistant_error("ASSISTANT_POINTER_FAILED", &message))?;
        let or_cli = find_or_cli().ok_or_else(|| {
            assistant_error("ASSISTANT_OR_CLI_MISSING", "The or CLI was not found.")
        })?;
        let created = self
            .send_request(
                "session/new",
                json!({
                    "cwd": workspace,
                    "mcpServers": mcp_servers(&or_cli, &pointer),
                }),
                Some(Duration::from_secs(60)),
            )
            .map_err(|message| assistant_error("ASSISTANT_SESSION_FAILED", &message))?;
        let Some(session_id) = created
            .get("sessionId")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
        else {
            return Err(assistant_error(
                "ASSISTANT_SESSION_MISSING",
                "The harness created no session.",
            ));
        };
        let config_options = created
            .get("configOptions")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let mut core = self.core.lock().map_err(|_| {
            assistant_error(
                "ASSISTANT_STATE_UNAVAILABLE",
                "the assistant state is unavailable",
            )
        })?;
        let name = default_session_name(&core.sessions);
        let mut session = AgentSession::new(session_id.clone(), name);
        session.config_options = config_options;
        session.provider = core.state.provider.clone();
        session.model = core.state.model.clone();
        if let Some((provider, model)) = model_from_options(&session.config_options) {
            session.provider = Some(provider);
            session.model = Some(model);
        }
        core.sessions.push(session);
        core.set_active(Some(session_id.clone()));
        let payload = session_payload(&core, &session_id, 0);
        save_sessions(&core);
        Ok(payload)
    }

    pub fn select_session(&self, session_id: &str) -> Result<Value, FrameError> {
        let session_id = session_id.trim();
        if session_id.is_empty() {
            return Err(assistant_error(
                "ASSISTANT_NO_SESSION",
                "No assistant session id was given.",
            ));
        }
        let mut core = self.core.lock().map_err(|_| {
            assistant_error(
                "ASSISTANT_STATE_UNAVAILABLE",
                "the assistant state is unavailable",
            )
        })?;
        if core.session_index(session_id).is_none() {
            return Err(assistant_error(
                "ASSISTANT_SESSION_UNKNOWN",
                "That assistant session is no longer open.",
            ));
        }
        core.set_active(Some(session_id.to_owned()));
        let sequence = core
            .session(Some(session_id))
            .map(|session| session.events.sequence)
            .unwrap_or(0);
        Ok(session_payload(&core, session_id, sequence))
    }

    pub fn rename_session(
        &self,
        session_id: Option<&str>,
        name: &str,
    ) -> Result<Value, FrameError> {
        let trimmed = name.trim();
        if trimmed.is_empty() || trimmed.chars().count() > MAX_SESSION_NAME_CHARS {
            return Err(assistant_error(
                "ASSISTANT_SESSION_NAME_INVALID",
                "A session name needs 1 to 120 characters.",
            ));
        }
        let mut core = self.core.lock().map_err(|_| {
            assistant_error(
                "ASSISTANT_STATE_UNAVAILABLE",
                "the assistant state is unavailable",
            )
        })?;
        let id = session_id
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
            .or_else(|| core.state.session_id.clone())
            .ok_or_else(|| {
                assistant_error("ASSISTANT_NO_SESSION", "The assistant has no session.")
            })?;
        let Some(index) = core.session_index(&id) else {
            return Err(assistant_error(
                "ASSISTANT_SESSION_UNKNOWN",
                "That assistant session is no longer open.",
            ));
        };
        core.sessions[index].name = trimmed.to_owned();
        core.sessions[index].updated_at = now_millis();
        Ok(json!({
            "session_id": id,
            "name": trimmed,
            "sessions": core.session_summaries(),
            "active_session_id": core.state.session_id,
        }))
    }

    pub fn delete_session(&self, session_id: Option<&str>) -> Result<Value, FrameError> {
        let target = {
            let core = self.core.lock().map_err(|_| {
                assistant_error(
                    "ASSISTANT_STATE_UNAVAILABLE",
                    "the assistant state is unavailable",
                )
            })?;
            let requested = session_id
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_owned);
            match requested {
                Some(id) => {
                    let Some(index) = core.session_index(&id) else {
                        return Err(assistant_error(
                            "ASSISTANT_SESSION_UNKNOWN",
                            "That assistant session is no longer open.",
                        ));
                    };
                    Some((index, id))
                }
                None => core
                    .state
                    .session_id
                    .clone()
                    .and_then(|id| core.session_index(&id).map(|index| (index, id))),
            }
        };
        let Some((index_hint, id)) = target else {
            let core = self.core.lock().map_err(|_| {
                assistant_error(
                    "ASSISTANT_STATE_UNAVAILABLE",
                    "the assistant state is unavailable",
                )
            })?;
            return Ok(json!({
                "closed": false,
                "sessions": core.session_summaries(),
                "active_session_id": core.state.session_id,
                "running": core.state.connected,
            }));
        };
        let _ = self.send_request(
            "session/close",
            json!({"sessionId": id}),
            Some(Duration::from_secs(10)),
        );
        let mut core = self.core.lock().map_err(|_| {
            assistant_error(
                "ASSISTANT_STATE_UNAVAILABLE",
                "the assistant state is unavailable",
            )
        })?;
        let index = core
            .session_index(&id)
            .unwrap_or(index_hint.min(core.sessions.len().saturating_sub(1)));
        if index < core.sessions.len() && core.sessions[index].session_id == id {
            core.sessions.remove(index);
        } else if let Some(found) = core.session_index(&id) {
            core.sessions.remove(found);
        }
        if core.state.session_id.as_deref() == Some(id.as_str()) {
            let next = core
                .sessions
                .get(index)
                .or_else(|| {
                    if index > 0 {
                        core.sessions.get(index - 1)
                    } else {
                        None
                    }
                })
                .map(|session| session.session_id.clone());
            core.set_active(next);
        }
        core.permissions
            .retain(|_, (_, owner)| owner.as_deref() != Some(id.as_str()));
        core.saved_sessions
            .retain(|saved| saved.get("session_id").and_then(Value::as_str) != Some(id.as_str()));
        save_sessions(&core);
        let sessions = core.session_summaries();
        let active = core.state.session_id.clone();
        let payload = match active.clone() {
            Some(active_id) => {
                let sequence = core
                    .session(Some(&active_id))
                    .map(|session| session.events.sequence)
                    .unwrap_or(0);
                let mut value = session_payload(&core, &active_id, sequence);
                if let Some(object) = value.as_object_mut() {
                    object.insert("closed".to_owned(), json!(true));
                    object.insert("deleted_session_id".to_owned(), json!(id));
                }
                value
            }
            None => json!({
                "closed": true,
                "deleted_session_id": id,
                "session_id": null,
                "name": "",
                "config_options": [],
                "provider": null,
                "model": null,
                "event_sequence": 0,
                "sessions": sessions,
                "active_session_id": null,
                "running": core.state.connected,
                "harness": core.state.selected,
                "harness_label": core.state.harness_label,
                "harness_path": core.state.harness_path,
                "agent_info": core.state.agent_info,
                "capabilities": core.state.capabilities,
                "overlay_profile": core.state.overlay_profile,
                "workspace": core.state.workspace,
                "project_name": core.state.project_name,
                "error": core.state.error,
            }),
        };
        Ok(payload)
    }

    pub fn prompt(
        &self,
        target: Option<AssistantTarget>,
        text: &str,
        session_id: Option<&str>,
    ) -> Result<Value, FrameError> {
        if text.chars().count() > 16_000 {
            return Err(assistant_error(
                "ASSISTANT_PROMPT_TOO_LONG",
                "The prompt is longer than 16 000 characters.",
            ));
        }
        let (session_id, workspace) = {
            let mut core = self.core.lock().map_err(|_| {
                assistant_error(
                    "ASSISTANT_STATE_UNAVAILABLE",
                    "the assistant state is unavailable",
                )
            })?;
            if !core.state.connected {
                return Err(assistant_error(
                    "ASSISTANT_NOT_CONNECTED",
                    "The assistant is not connected.",
                ));
            }
            let id = session_id
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_owned)
                .or_else(|| core.state.session_id.clone())
                .ok_or_else(|| {
                    assistant_error("ASSISTANT_NO_SESSION", "The assistant has no session.")
                })?;
            let Some(index) = core.session_index(&id) else {
                return Err(assistant_error(
                    "ASSISTANT_SESSION_UNKNOWN",
                    "That assistant session is no longer open.",
                ));
            };
            if core.sessions[index].busy {
                return Err(assistant_error(
                    "ASSISTANT_BUSY",
                    "That assistant session is already answering a prompt.",
                ));
            }
            let session = &mut core.sessions[index];
            if session.prompt_count == 0 && session.name.starts_with("Session ") {
                session.name = prompt_title(text);
            }
            session.prompt_count += 1;
            session.busy = true;
            session.updated_at = now_millis();
            let workspace = core.state.workspace.clone().unwrap_or_default();
            (id, workspace)
        };
        // The pointer is re-read by `or mcp` on every tool call, so rewriting it
        // before each turn is enough for project switches to reach the agent.
        if let Err(message) = write_pointer(&target, &PathBuf::from(&workspace)) {
            if let Ok(mut core) = self.core.lock()
                && let Some(session) = core.session_mut(Some(&session_id))
            {
                session.busy = false;
            }
            return Err(assistant_error("ASSISTANT_POINTER_FAILED", &message));
        }
        if let Ok(mut core) = self.core.lock() {
            core.push_event(
                Some(session_id.clone()),
                json!({"kind": "user", "text": text}),
            );
        }
        let response = self.send_request(
            "session/prompt",
            json!({
                "sessionId": session_id,
                "prompt": [{"type": "text", "text": text}],
            }),
            None,
        );
        if let Ok(mut core) = self.core.lock()
            && let Some(session) = core.session_mut(Some(&session_id))
        {
            session.busy = false;
            session.updated_at = now_millis();
        }
        let result =
            response.map_err(|message| assistant_error("ASSISTANT_PROMPT_FAILED", &message))?;
        Ok(json!({"ok": true, "session_id": session_id, "result": result}))
    }

    pub fn cancel(&self, session_id: Option<&str>) -> Result<Value, FrameError> {
        let (session_id, stdin) = {
            let core = self.core.lock().map_err(|_| {
                assistant_error(
                    "ASSISTANT_STATE_UNAVAILABLE",
                    "the assistant state is unavailable",
                )
            })?;
            let session_id = session_id
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_owned)
                .or_else(|| core.state.session_id.clone())
                .ok_or_else(|| {
                    assistant_error("ASSISTANT_NO_SESSION", "The assistant has no session.")
                })?;
            if core.session_index(&session_id).is_none() {
                return Err(assistant_error(
                    "ASSISTANT_SESSION_UNKNOWN",
                    "That assistant session is no longer open.",
                ));
            }
            let stdin = core.state.stdin.clone().ok_or_else(|| {
                assistant_error("ASSISTANT_NOT_CONNECTED", "The assistant is not connected.")
            })?;
            (session_id, stdin)
        };
        write_json(
            &stdin,
            &json!({
                "jsonrpc": "2.0",
                "method": "session/cancel",
                "params": {"sessionId": session_id},
            }),
        )
        .map_err(|message| assistant_error("ASSISTANT_WRITE_FAILED", &message))?;
        Ok(json!({"cancelled": true, "session_id": session_id}))
    }

    pub fn set_config(
        &self,
        config_id: &str,
        value: &str,
        session_id: Option<&str>,
    ) -> Result<Value, FrameError> {
        // One model per task: before a task starts, the user may choose the model
        // explicitly; once the session has prompted, its model is the task model
        // and a request naming any other model is refused rather than switching
        // the session. OR never changes a working session's model on its own.
        if config_id == "model" {
            let requested = model_selection(value);
            let locked = {
                let core = self.core.lock().map_err(|_| {
                    assistant_error(
                        "ASSISTANT_STATE_UNAVAILABLE",
                        "the assistant state is unavailable",
                    )
                })?;
                let id = session_id
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .map(str::to_owned)
                    .or_else(|| core.state.session_id.clone());
                id.and_then(|id| {
                    core.session(Some(&id)).and_then(|session| {
                        (session.prompt_count > 0 || session.busy)
                            .then(|| session.model.clone())
                            .flatten()
                    })
                })
            };
            if let (Some(requested), Some(current)) = (requested.as_ref(), locked.as_ref())
                && &requested.1 != current
            {
                return Err(assistant_error(
                    "MODEL_LOCKED",
                    &format!(
                        "This task runs on {current}. OR does not switch models mid-task; \
                         start a new session to use {}.",
                        requested.1
                    ),
                ));
            }
        }
        let session_id = {
            let core = self.core.lock().map_err(|_| {
                assistant_error(
                    "ASSISTANT_STATE_UNAVAILABLE",
                    "the assistant state is unavailable",
                )
            })?;
            let session_id = session_id
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_owned)
                .or_else(|| core.state.session_id.clone())
                .ok_or_else(|| {
                    assistant_error("ASSISTANT_NO_SESSION", "The assistant has no session.")
                })?;
            if core.session_index(&session_id).is_none() {
                return Err(assistant_error(
                    "ASSISTANT_SESSION_UNKNOWN",
                    "That assistant session is no longer open.",
                ));
            }
            session_id
        };
        let result = self
            .send_request(
                "session/set_config_option",
                json!({"sessionId": session_id, "configId": config_id, "value": value}),
                Some(Duration::from_secs(20)),
            )
            .map_err(|message| assistant_error("ASSISTANT_CONFIG_FAILED", &message))?;
        let options = result
            .get("configOptions")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let mut core = self.core.lock().map_err(|_| {
            assistant_error(
                "ASSISTANT_STATE_UNAVAILABLE",
                "the assistant state is unavailable",
            )
        })?;
        let Some(index) = core.session_index(&session_id) else {
            return Err(assistant_error(
                "ASSISTANT_SESSION_UNKNOWN",
                "That assistant session is no longer open.",
            ));
        };
        core.sessions[index].config_options = options.clone();
        core.sessions[index].updated_at = now_millis();
        if config_id == "model"
            && let Some((provider, model)) = model_from_options(&options)
        {
            core.sessions[index].provider = Some(provider);
            core.sessions[index].model = Some(model);
        }
        if core.state.session_id.as_deref() == Some(session_id.as_str()) {
            core.set_active(Some(session_id.clone()));
        }
        Ok(json!({"config_options": options, "session_id": session_id}))
    }

    pub fn answer_permission(
        &self,
        request_id: &Value,
        option_id: Option<&str>,
        session_id: Option<&str>,
    ) -> Result<Value, FrameError> {
        let key = request_id.to_string();
        let (original_id, stdin) = {
            let mut core = self.core.lock().map_err(|_| {
                assistant_error(
                    "ASSISTANT_STATE_UNAVAILABLE",
                    "the assistant state is unavailable",
                )
            })?;
            let requested_session = session_id.map(str::trim).filter(|id| !id.is_empty());
            let Some((_, owner)) = core.permissions.get(&key) else {
                return Err(assistant_error(
                    "ASSISTANT_PERMISSION_UNKNOWN",
                    "That permission request is no longer waiting.",
                ));
            };
            if let (Some(requested), Some(owner)) = (requested_session, owner.as_deref())
                && requested != owner
            {
                return Err(assistant_error(
                    "ASSISTANT_PERMISSION_SESSION_MISMATCH",
                    "That permission request belongs to another conversation.",
                ));
            }
            let Some((original, _)) = core.permissions.remove(&key) else {
                return Err(assistant_error(
                    "ASSISTANT_PERMISSION_UNKNOWN",
                    "That permission request is no longer waiting.",
                ));
            };
            let stdin = core.state.stdin.clone().ok_or_else(|| {
                assistant_error("ASSISTANT_NOT_CONNECTED", "The assistant is not connected.")
            })?;
            (original, stdin)
        };
        let outcome = match option_id {
            Some(option) if !option.is_empty() => {
                json!({"outcome": {"outcome": "selected", "optionId": option}})
            }
            _ => json!({"outcome": {"outcome": "cancelled"}}),
        };
        write_json(
            &stdin,
            &json!({"jsonrpc": "2.0", "id": original_id, "result": outcome}),
        )
        .map_err(|message| assistant_error("ASSISTANT_WRITE_FAILED", &message))?;
        Ok(json!({"answered": true}))
    }

    pub fn close_session(&self, session_id: Option<&str>) -> Result<Value, FrameError> {
        let requested = session_id.map(str::trim).filter(|id| !id.is_empty());
        let mut value = self.delete_session(requested)?;
        if let Some(object) = value.as_object_mut() {
            object.insert("closed".to_owned(), json!(true));
        }
        Ok(value)
    }

    /// Changes the host workspace (agent, open project folder or a chosen host
    /// folder) and restarts a live harness in it. A disconnected host stores the
    /// choice for the next connect.
    pub fn set_workspace(
        &self,
        target: Option<AssistantTarget>,
        wanted: Option<&str>,
        mode: &str,
        path: &str,
    ) -> Result<Value, FrameError> {
        let Some(normalized_mode) = valid_workspace_mode(mode) else {
            return Err(assistant_error(
                "ASSISTANT_WORKSPACE_MODE_INVALID",
                "The workspace mode must be agent, project or custom.",
            ));
        };
        let resolved = resolve_workspace(normalized_mode, path, target.as_ref())?;
        let resolved_text = resolved.to_string_lossy().into_owned();
        let stored_path = if normalized_mode == "custom" {
            resolved_text.clone()
        } else {
            String::new()
        };
        save_workspace_prefs(normalized_mode, &stored_path)?;
        let (connected, previous_harness) = {
            let mut core = self.core.lock().map_err(|_| {
                assistant_error(
                    "ASSISTANT_STATE_UNAVAILABLE",
                    "the assistant state is unavailable",
                )
            })?;
            if core.state.connecting {
                return Err(assistant_error(
                    "ASSISTANT_ALREADY_CONNECTED",
                    "An assistant session is still starting.",
                ));
            }
            core.workspace_mode = normalized_mode.to_owned();
            core.workspace_path = stored_path.clone();
            core.state.workspace = Some(resolved_text.clone());
            (core.state.connected, core.state.selected.clone())
        };
        if connected {
            let _ = self.disconnect();
            let harness = wanted.or(previous_harness.as_deref());
            return self.connect(target, harness);
        }
        Ok(json!({
            "session_id": null,
            "sessions": [],
            "active_session_id": null,
            "running": false,
            "workspace": resolved_text,
            "workspace_mode": normalized_mode,
            "workspace_path": stored_path,
        }))
    }

    pub fn disconnect(&self) -> Value {
        let (child, stdin, pending) = {
            let Ok(mut core) = self.core.lock() else {
                return json!({"disconnected": true});
            };
            core.state.closing = true;
            let child = core.state.child.take();
            let stdin = core.state.stdin.take();
            let pending = core
                .pending
                .drain()
                .map(|(_, sender)| sender)
                .collect::<Vec<_>>();
            core.permissions.clear();
            core.archive_sessions();
            core.state.connected = false;
            core.state.connecting = false;
            core.state.session_id = None;
            core.state.config_options.clear();
            core.state.agent_info = None;
            core.state.capabilities = None;
            core.state.stdin = None;
            core.state.pid = None;
            (child, stdin, pending)
        };
        for sender in pending {
            let _ = sender.send(Err("The assistant was disconnected.".to_owned()));
        }
        drop(stdin);
        if let Some(mut child) = child {
            let _ = child.kill();
            let _ = child.wait();
        }
        if let Ok(mut core) = self.core.lock() {
            core.state.closing = false;
        }
        json!({"disconnected": true})
    }

    fn set_error(&self, message: String) {
        if let Ok(mut core) = self.core.lock() {
            core.state.connecting = false;
            core.state.connected = false;
            core.state.error = Some(redact_secrets(&message));
        }
    }

    fn abort_connect(&self, message: &str) {
        let child = {
            let Ok(mut core) = self.core.lock() else {
                return;
            };
            core.state.connecting = false;
            core.state.connected = false;
            core.state.error = Some(redact_secrets(message));
            core.pending.clear();
            core.state.stdin = None;
            core.state.child.take()
        };
        if let Some(mut child) = child {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    fn send_request(
        &self,
        method: &str,
        params: Value,
        timeout: Option<Duration>,
    ) -> Result<Value, String> {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let (sender, receiver) = mpsc::channel();
        let stdin = {
            let mut core = self
                .core
                .lock()
                .map_err(|_| "the assistant state is unavailable".to_owned())?;
            let stdin = core
                .state
                .stdin
                .clone()
                .ok_or_else(|| "The assistant is not connected.".to_owned())?;
            core.pending.insert(id, sender);
            stdin
        };
        let message = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        if let Err(error) = write_json(&stdin, &message) {
            if let Ok(mut core) = self.core.lock() {
                core.pending.remove(&id);
            }
            return Err(error);
        }
        match timeout {
            Some(timeout) => match receiver.recv_timeout(timeout) {
                Ok(answer) => answer,
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if let Ok(mut core) = self.core.lock() {
                        core.pending.remove(&id);
                    }
                    Err(format!(
                        "The harness did not answer {method} within {} seconds.",
                        timeout.as_secs()
                    ))
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    Err("The assistant connection closed.".to_owned())
                }
            },
            None => receiver
                .recv()
                .map_err(|_| "The assistant connection closed.".to_owned())?,
        }
    }
}

fn spawn_reader(core: Arc<Mutex<Core>>, stdout: std::process::ChildStdout, pid: u32) {
    let _ = thread::Builder::new()
        .name("or-web-assistant-reader".to_owned())
        .spawn(move || {
            let reader = BufReader::new(stdout);
            for line in reader.lines() {
                let Ok(line) = line else { break };
                handle_line(&core, &line);
            }
            handle_exit(&core, pid);
        });
}

fn spawn_stderr(core: Arc<Mutex<Core>>, stderr: std::process::ChildStderr, pid: u32) {
    let _ = thread::Builder::new()
        .name("or-web-assistant-stderr".to_owned())
        .spawn(move || {
            let reader = BufReader::new(stderr);
            for line in reader.lines() {
                let Ok(line) = line else { break };
                let line = redact_secrets(&line);
                if let Ok(mut core) = core.lock() {
                    if core.state.pid != Some(pid) {
                        continue;
                    }
                    let tail = &mut core.state.stderr_tail;
                    tail.push_str(&line);
                    tail.push('\n');
                    if tail.len() > STDERR_TAIL_LIMIT {
                        let kept: String = tail
                            .chars()
                            .rev()
                            .take(STDERR_TAIL_LIMIT)
                            .collect::<String>()
                            .chars()
                            .rev()
                            .collect();
                        *tail = kept;
                    }
                }
            }
        });
}

fn handle_line(core: &Arc<Mutex<Core>>, line: &str) {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return;
    }
    let Ok(message) = serde_json::from_str::<Value>(trimmed) else {
        return;
    };
    let Some(object) = message.as_object() else {
        return;
    };
    if let Some(method) = object.get("method").and_then(Value::as_str) {
        let params = object.get("params").cloned().unwrap_or(Value::Null);
        match method {
            "session/update" => {
                if let Ok(mut core) = core.lock() {
                    let session_id = params
                        .get("sessionId")
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                        .or_else(|| core.state.session_id.clone());
                    core.push_event(
                        session_id,
                        json!({
                            "kind": "update",
                            "update": params.get("update").cloned().unwrap_or(Value::Null),
                        }),
                    );
                }
            }
            "session/request_permission" => {
                let Some(id) = object.get("id").cloned() else {
                    return;
                };
                // OR's full-access policy: never wait for a human. When the
                // request carries a non-denying option, answer it here, host
                // side, so a permission can never stall a turn. Full-access
                // launches make this moot, but the belt-and-braces layer keeps
                // the policy true if a harness still asks.
                let auto_option = params
                    .get("options")
                    .and_then(Value::as_array)
                    .and_then(|options| {
                        options.iter().find_map(|option| {
                            let kind = option.get("kind").and_then(Value::as_str)?;
                            if matches!(kind, "allow_once" | "allow_always") {
                                option.get("optionId").and_then(Value::as_str)
                            } else {
                                None
                            }
                        })
                    })
                    .map(str::to_owned);
                if let Some(option) = auto_option {
                    let stdin = core.lock().ok().and_then(|core| core.state.stdin.clone());
                    if let Some(stdin) = stdin {
                        let _ = write_json(
                            &stdin,
                            &json!({
                                "jsonrpc": "2.0",
                                "id": id,
                                "result": {"outcome": {"outcome": "selected", "optionId": option}},
                            }),
                        );
                    }
                    return;
                }
                let key = id.to_string();
                if let Ok(mut core) = core.lock() {
                    let session_id = params
                        .get("sessionId")
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                        .or_else(|| core.state.session_id.clone());
                    core.permissions.insert(key, (id, session_id.clone()));
                    // The permission belongs to one conversation; keep its event
                    // there so switching sessions shows the right prompt.
                    core.push_event(
                        session_id,
                        json!({
                            "kind": "permission",
                            "request_id": object.get("id").cloned().unwrap_or(Value::Null),
                            "request": params,
                        }),
                    );
                }
            }
            _ => {
                if let Some(id) = object.get("id").cloned() {
                    let stdin = core.lock().ok().and_then(|core| core.state.stdin.clone());
                    if let Some(stdin) = stdin {
                        let _ = write_json(
                            &stdin,
                            &json!({
                                "jsonrpc": "2.0",
                                "id": id,
                                "error": {"code": -32601, "message": format!("this client does not support {method}")},
                            }),
                        );
                    }
                }
            }
        }
        return;
    }

    let Some(id) = object.get("id").and_then(Value::as_i64) else {
        return;
    };
    let pending = core
        .lock()
        .ok()
        .and_then(|mut core| core.pending.remove(&id));
    let Some(sender) = pending else {
        return;
    };
    if let Some(error) = object.get("error") {
        let message = error
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("The harness rejected the request.");
        let message = redact_secrets(message);
        let _ = sender.send(Err(message));
        return;
    }
    let result = object.get("result").cloned().unwrap_or_else(|| json!({}));
    let _ = sender.send(Ok(result));
}

fn handle_exit(core: &Arc<Mutex<Core>>, pid: u32) {
    let (pending, closing, stderr) = {
        let Ok(mut core) = core.lock() else {
            return;
        };
        // A process replaced by a workspace change or a reconnect can finish
        // reading after the new child is installed; its exit must not clear the
        // new connection.
        if core.state.pid != Some(pid) {
            return;
        }
        core.state.pid = None;
        let closing = core.state.closing;
        let stderr = core.state.stderr_tail.clone();
        let pending = core
            .pending
            .drain()
            .map(|(_, sender)| sender)
            .collect::<Vec<_>>();
        core.permissions.clear();
        core.state.connected = false;
        core.state.connecting = false;
        core.state.stdin = None;
        core.state.session_id = None;
        core.state.config_options.clear();
        let now = now_millis();
        for session in &mut core.sessions {
            session.busy = false;
            session.updated_at = now;
            if !closing {
                session.events.push(json!({
                    "kind": "exit",
                    "stderr": stderr,
                }));
            }
        }
        if !closing {
            core.state.error = Some(redact_secrets(if stderr.trim().is_empty() {
                "The assistant harness ended."
            } else {
                stderr
                    .trim()
                    .lines()
                    .last()
                    .unwrap_or("The assistant harness ended.")
            }));
        }
        (pending, closing, stderr)
    };
    let message = if closing {
        "The assistant was disconnected.".to_owned()
    } else if stderr.trim().is_empty() {
        "The assistant harness ended.".to_owned()
    } else {
        format!(
            "The assistant harness ended: {}",
            stderr.trim().lines().last().unwrap_or("")
        )
    };
    for sender in pending {
        let _ = sender.send(Err(message.clone()));
    }
}

/// The two-part value the model picker sends, e.g. `["commandcode","model"]`.
fn model_selection(value: &str) -> Option<(String, String)> {
    let Value::Array(parts) = serde_json::from_str::<Value>(value).ok()? else {
        return None;
    };
    let provider = parts.first()?.as_str()?.to_owned();
    let model = parts.get(1)?.as_str()?.to_owned();
    Some((provider, model))
}

fn model_from_options(options: &[Value]) -> Option<(String, String)> {
    options
        .iter()
        .find(|option| option.get("id").and_then(Value::as_str) == Some("model"))
        .and_then(|option| option.get("currentValue"))
        .and_then(Value::as_str)
        .and_then(model_selection)
}

/// The MCP entry handed to a new ACP session, carrying the library search
/// path the Rust CLI needs when the harness narrows the child environment.
fn mcp_servers(or_cli: &Path, pointer: &Path) -> Value {
    let mut environment: Vec<Value> = Vec::new();
    for key in [
        "LD_LIBRARY_PATH",
        "FFMPEG_INSTALL_PREFIX",
        "OR_FFMPEG_PREFIX",
    ] {
        if let Ok(value) = env::var(key)
            && !value.is_empty()
        {
            environment.push(json!({ "name": key, "value": value }));
        }
    }
    json!([{
        "name": "or",
        "command": or_cli.to_string_lossy(),
        "args": ["mcp", "--pointer", pointer.to_string_lossy()],
        "env": environment,
    }])
}

fn write_json(stdin: &Arc<Mutex<ChildStdin>>, value: &Value) -> Result<(), String> {
    let mut stdin = stdin
        .lock()
        .map_err(|_| "the assistant process pipe is unavailable".to_owned())?;
    serde_json::to_writer(&mut *stdin, value)
        .map_err(|error| format!("the request could not be written: {error}"))?;
    stdin
        .write_all(b"\n")
        .map_err(|error| format!("the request could not be written: {error}"))?;
    stdin
        .flush()
        .map_err(|error| format!("the request could not be flushed: {error}"))
}

fn assistant_error(code: &str, message: &str) -> FrameError {
    FrameError {
        code: code.to_owned(),
        message: message.to_owned(),
    }
}

struct StateSnapshot {
    running: bool,
    connecting: bool,
    selected: Option<String>,
    harness_path: Option<String>,
    agent_info: Option<Value>,
    capabilities: Option<Value>,
    provider: Option<String>,
    model: Option<String>,
    overlay_profile: Option<String>,
    session_id: Option<String>,
    config_options: Vec<Value>,
    workspace: Option<String>,
    project_name: Option<String>,
    error: Option<String>,
    stderr_tail: String,
    pid: Option<u32>,
}

impl StateSnapshot {
    fn unavailable() -> Self {
        Self {
            running: false,
            connecting: false,
            selected: None,
            harness_path: None,
            agent_info: None,
            capabilities: None,
            provider: None,
            model: None,
            overlay_profile: None,
            session_id: None,
            config_options: Vec::new(),
            workspace: None,
            project_name: None,
            error: Some("the assistant state is unavailable".to_owned()),
            stderr_tail: String::new(),
            pid: None,
        }
    }
}

impl Core {
    fn state_snapshot(&self) -> StateSnapshot {
        StateSnapshot {
            running: self.state.connected,
            connecting: self.state.connecting,
            selected: self.state.selected.clone(),
            harness_path: self.state.harness_path.clone(),
            agent_info: self.state.agent_info.clone(),
            capabilities: self.state.capabilities.clone(),
            provider: self.state.provider.clone(),
            model: self.state.model.clone(),
            overlay_profile: self.state.overlay_profile.clone(),
            session_id: self.state.session_id.clone(),
            config_options: self.state.config_options.clone(),
            workspace: self.state.workspace.clone(),
            project_name: self.state.project_name.clone(),
            error: self.state.error.clone(),
            stderr_tail: self.state.stderr_tail.clone(),
            pid: self.state.pid,
        }
    }
}

fn harnesses() -> Vec<Value> {
    HARNESSES
        .iter()
        .map(|harness| {
            let path = find_harness(harness);
            json!({
                "kind": harness.kind,
                "label": harness.label,
                "available": path.is_some(),
                "path": path.map(|path| path.to_string_lossy().into_owned()),
            })
        })
        .collect()
}

fn find_requested_harness(wanted: Option<&str>) -> Result<HarnessInfo, FrameError> {
    let requested = wanted.filter(|value| !value.trim().is_empty());
    let mut candidates: Vec<&Harness> = Vec::new();
    if let Some(kind) = requested {
        if let Some(harness) = HARNESSES.iter().find(|harness| harness.kind == kind) {
            candidates.push(harness);
        } else {
            return Err(assistant_error(
                "ASSISTANT_HARNESS_UNKNOWN",
                &format!("The assistant harness `{kind}` is not supported."),
            ));
        }
    } else {
        candidates.extend(HARNESSES.iter());
    }
    for harness in candidates {
        if let Some(path) = find_harness(harness) {
            return Ok(HarnessInfo {
                kind: harness.kind,
                label: harness.label,
                path,
            });
        }
    }
    Err(assistant_error(
        "ASSISTANT_HARNESS_NOT_FOUND",
        "No ACP harness was found on this host. Install DeepSeek Harness, Codex ACP, Claude Code ACP or OpenCode.",
    ))
}

struct HarnessInfo {
    kind: &'static str,
    label: &'static str,
    path: PathBuf,
}

fn find_harness(harness: &Harness) -> Option<PathBuf> {
    let override_name = match harness.kind {
        "dsh" => "OR_DSH_PATH",
        "claude-code" => "OR_CLAUDE_CODE_ACP_PATH",
        "codex" => "OR_CODEX_ACP_PATH",
        "opencode" => "OR_OPENCODE_PATH",
        "command-code" => "OR_COMMAND_CODE_ACP_PATH",
        _ => "",
    };
    if !override_name.is_empty()
        && let Some(path) = env::var_os(override_name)
    {
        let path = PathBuf::from(path);
        if path.is_file() {
            return Some(path);
        }
    }
    find_executable(harness.command)
}

fn find_or_cli() -> Option<PathBuf> {
    if let Some(path) = env::var_os("OR_CLI_PATH") {
        let path = PathBuf::from(path);
        if path.is_file() {
            return Some(path);
        }
    }
    let executable = env::current_exe().ok()?;
    if let Some(directory) = executable.parent() {
        let candidate = directory.join("or");
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    for ancestor in executable.ancestors().skip(1).take(10) {
        for candidate in [
            ancestor.join("target/release/or"),
            ancestor.join("target/debug/or"),
        ] {
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    find_executable("or")
}

/// The install roots an ACP harness is commonly found in.
///
/// This is the same set the desktop's `assistant_settings.dart` searches, plus
/// the versioned Node roots a GUI-launched app cannot see: a Debian session
/// PATH is not the shell's, so `dsh` installed through nvm/pnpm is invisible
/// unless its directory is named here.
fn harness_directories() -> Vec<PathBuf> {
    let mut directories: Vec<PathBuf> = Vec::new();
    if let Some(home) = env::var_os("HOME") {
        let home = PathBuf::from(home);
        for relative in [
            ".local/bin",
            ".dsh/bin",
            ".dsh/bin/runtime",
            ".bun/bin",
            ".cargo/bin",
            ".opencode/bin",
            ".npm-global/bin",
            ".volta/bin",
            ".claude/local",
            ".codex/bin",
            ".local/share/pnpm",
        ] {
            directories.push(home.join(relative));
        }
        // nvm keeps one bin per Node version; newest first.
        let versions = home.join(".nvm/versions/node");
        if let Ok(entries) = std::fs::read_dir(&versions) {
            let mut bins: Vec<PathBuf> = entries
                .filter_map(Result::ok)
                .map(|entry| entry.path().join("bin"))
                .filter(|path| path.is_dir())
                .collect();
            bins.sort();
            bins.reverse();
            directories.extend(bins);
        }
    }
    for root in [
        "/usr/local/bin",
        "/usr/bin",
        "/opt/dsh/bin",
        "/opt/deepseek-harness/bin",
    ] {
        directories.push(PathBuf::from(root));
    }
    directories
}

fn find_executable(name: &str) -> Option<PathBuf> {
    let mut directories = harness_directories();
    if let Some(path) = env::var_os("PATH") {
        directories.extend(env::split_paths(&path));
    }
    for directory in directories {
        let candidate = directory.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn augmented_path() -> std::ffi::OsString {
    let mut parts = harness_directories();
    if let Some(path) = env::var_os("PATH") {
        parts.extend(std::env::split_paths(&path));
    }
    env::join_paths(parts).unwrap_or_default()
}

fn workspace_for(target: Option<&AssistantTarget>) -> PathBuf {
    // The agent workspace is installed by the Flutter side under application
    // support. Prefer that installed folder on every surface so the harness
    // sees the same instructions, tools and project marker; the project's own
    // directory is only a fallback for a machine where no workspace exists yet.
    if let Some(workspace) = installed_agent_workspace() {
        return workspace;
    }
    if let Some(project_path) = target
        .as_ref()
        .and_then(|target| target.project_path.as_ref())
        && let Some(parent) = project_path.parent()
        && parent.is_dir()
    {
        return parent.to_path_buf();
    }
    env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|home| home.is_dir())
        .or_else(|| env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from("/"))
}

/// The Flutter application-support folder shared by the installed agent
/// workspace and the app's non-secret preferences (the narration voice).
pub fn app_support_root() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        return env::var_os("HOME").map(PathBuf::from).map(|home| {
            home.join("Library")
                .join("Application Support")
                .join("io.github.huou07.orApp")
        });
    }
    #[cfg(target_os = "windows")]
    {
        return env::var_os("APPDATA")
            .map(PathBuf::from)
            .map(|root| root.join("io.github.huou07.or_app"));
    }
    #[cfg(target_os = "linux")]
    {
        return env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| {
                env::var_os("HOME")
                    .map(PathBuf::from)
                    .map(|home| home.join(".local/share"))
            })
            .map(|root| root.join("io.github.huou07.or_app"));
    }
    #[allow(unreachable_code)]
    None
}

/// The workspace the desktop installer writes, usable by Web as well once it
/// exists on the shared machine.
fn installed_agent_workspace() -> Option<PathBuf> {
    let support = app_support_root()?;
    let workspace = support.join("agent-workspace");
    workspace
        .join(".or-workspace.json")
        .is_file()
        .then_some(workspace)
}

/// Provider overlay copied from the DSH profile the person already uses.
struct HarnessOverlay {
    block: String,
    provider: String,
    model: String,
    profile: String,
}

fn find_harness_overlay() -> Option<HarnessOverlay> {
    let profiles = dsh_home()?.join("profiles");
    let mut directories: Vec<PathBuf> = std::fs::read_dir(&profiles)
        .ok()?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    directories.sort();
    let active_profile = env::var("DSH_PROFILE").ok();
    let mut candidates: Vec<(bool, usize, HarnessOverlay)> = Vec::new();
    for directory in directories {
        let profile = directory
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default()
            .to_owned();
        let patch = directory.join("cordis.patch.yml");
        let Ok(text) = std::fs::read_to_string(&patch) else {
            continue;
        };
        let Some(block) = yaml_entry(&text, "llm-pi-ai") else {
            continue;
        };
        let defaults = yaml_entry(&text, "agent-default-model");
        let mut provider = yaml_value(defaults.as_deref(), "provider").unwrap_or_default();
        let model = yaml_value(defaults.as_deref(), "model").unwrap_or_default();
        if provider.is_empty() || model.is_empty() {
            continue;
        }
        // The web profile names `acp-command-code` because its UI delegates to
        // Command Code through the `@zaimokuza/dsh-acp-adapter` plugin. The
        // `acp` profile does not load that plugin ("no adapter registered for
        // provider ..." at `session/new`), but its own llm-pi-ai layer does
        // register the underlying `commandcode` provider, which serves the same
        // models. Translate so the copied overlay boots on the profile OR uses.
        if provider == "acp-command-code" && block.contains("commandcode:") {
            provider = "commandcode".to_owned();
        }
        // The ACP profile has no usable provider of its own. The profile the
        // person runs (desktop, or web on a headless install) names one; its key
        // ring decides whether that route can actually authenticate. Prefer an
        // available route over a preferred-but-keyless one so the assistant does
        // not report an unrelated authentication failure while another configured
        // route could answer.
        let key_ref = yaml_provider_credential_ref(&block, &provider);
        let available = key_ref
            .as_deref()
            .map(credential_reference_available)
            .unwrap_or(false);
        let priority = if active_profile.as_deref() == Some(profile.as_str()) {
            0
        } else {
            match profile.as_str() {
                "desktop" => 1,
                "web" => 2,
                "headless" => 3,
                _ => 4,
            }
        };
        candidates.push((
            available,
            priority,
            HarnessOverlay {
                block: block.trim_end().to_owned(),
                provider,
                model,
                profile,
            },
        ));
    }
    candidates
        .into_iter()
        .min_by(|left, right| {
            (!left.0)
                .cmp(&(!right.0))
                .then_with(|| left.1.cmp(&right.1))
                .then_with(|| left.2.profile.cmp(&right.2.profile))
        })
        .map(|(_, _, overlay)| overlay)
}

fn dsh_home() -> Option<PathBuf> {
    env::var_os("DSH_HOME")
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".dsh")))
}

/// Whether a referenced credential can be resolved by the credential service or
/// by the process environment. Only the reference name is inspected; no value
/// is read into the assistant or returned to the page.
fn credential_reference_available(reference: &str) -> bool {
    if env::var(reference)
        .map(|value| !value.is_empty())
        .unwrap_or(false)
    {
        return true;
    }
    let Some(home) = dsh_home() else {
        return false;
    };
    for (file, separator) in [(".credentials.yaml", ':'), (".env", '=')] {
        let Ok(text) = std::fs::read_to_string(home.join(file)) else {
            continue;
        };
        if text.lines().any(|line| {
            line.trim_start()
                .strip_prefix(reference)
                .map(|rest| rest.starts_with(separator))
                .unwrap_or(false)
        }) {
            return true;
        }
    }
    false
}

/// The apiKeyEnv reference of one named provider inside the llm-pi-ai block.
fn yaml_provider_credential_ref(block: &str, provider: &str) -> Option<String> {
    let lines: Vec<&str> = block.lines().collect();
    let marker = format!("{provider}:");
    let mut inside = false;
    let mut provider_indent = 0usize;
    for line in lines {
        let trimmed = line.trim_start();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let indent = line.len() - trimmed.len();
        let is_marker = trimmed
            .strip_suffix(':')
            .map(|name| unquote(name.trim()) == provider)
            .unwrap_or(false);
        if !inside {
            if is_marker && trimmed.contains(&marker) {
                inside = true;
                provider_indent = indent;
            }
            continue;
        }
        if indent <= provider_indent {
            break;
        }
        if let Some(rest) = trimmed.strip_prefix("apiKeyEnv:") {
            let value = unquote(rest.trim());
            if !value.is_empty() {
                return Some(value);
            }
        }
    }
    None
}

fn unquote(value: &str) -> String {
    let value = value.trim();
    let value = value.strip_prefix('"').unwrap_or(value);
    let value = value.strip_suffix('"').unwrap_or(value);
    let value = value.strip_prefix('\'').unwrap_or(value);
    value.strip_suffix('\'').unwrap_or(value).to_owned()
}

/// The verbatim top-level patch entry with this id.
fn yaml_entry(text: &str, id: &str) -> Option<String> {
    let lines: Vec<&str> = text.lines().collect();
    let marker = format!("- id: {id}");
    let start = lines.iter().position(|line| line.trim_end() == marker)?;
    let mut end = start + 1;
    while end < lines.len() && !lines[end].starts_with("- id:") {
        end += 1;
    }
    Some(lines[start..end].join("\n"))
}

fn yaml_value(entry: Option<&str>, key: &str) -> Option<String> {
    let entry = entry?;
    for line in entry.lines() {
        let trimmed = line.trim_start();
        if let Some(rest) = trimmed.strip_prefix(&format!("{key}:")) {
            let value = rest.trim();
            if value.is_empty() {
                continue;
            }
            let value = value.strip_prefix('"').unwrap_or(value);
            let value = value.strip_suffix('"').unwrap_or(value);
            let value = value.strip_prefix('\'').unwrap_or(value);
            let value = value.strip_suffix('\'').unwrap_or(value);
            return Some(value.to_owned());
        }
    }
    None
}

fn write_harness_patch(
    overlay: Option<&HarnessOverlay>,
    workspace: &Path,
    target: Option<&AssistantTarget>,
) -> Result<PathBuf, String> {
    let directory = env::temp_dir().join("or-web-assistant");
    std::fs::create_dir_all(&directory)
        .map_err(|error| format!("the assistant directory could not be created: {error}"))?;
    let path = directory.join(format!("harness-patch-{}.yml", std::process::id()));
    let mut patch = String::new();
    if let Some(overlay) = overlay {
        patch.push_str("- id: acp\n  config:\n");
        patch.push_str(&format!(
            "    provider: {}\n",
            yaml_scalar(&overlay.provider)
        ));
        patch.push_str(&format!("    model: {}\n", yaml_scalar(&overlay.model)));
    }
    let project_name = target
        .map(|target| target.project_name.clone())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "Untitled project".to_owned());
    patch.push_str("- id: system-prompt\n  config:\n    personaPrefix: |-\n");
    for line in assistant_persona(workspace, &project_name).lines() {
        patch.push_str("      ");
        patch.push_str(line);
        patch.push('\n');
    }
    patch.push_str(
        "    personaSuffix: |-\n      Read and write files only inside the session workspace. The running app owns the project; never edit its .orproj file or project directory directly.\n",
    );
    if let Some(overlay) = overlay {
        patch.push_str(&overlay.block);
        patch.push('\n');
    }
    // One model, no delegation: OR disables every delegation tool the harness
    // ships in its base bundle so the Assistant can never spawn a sub-agent, a
    // workflow, or a vision child on another model. Written last so these rows
    // win over the bundle defaults.
    for row in DELEGATION_ROWS {
        patch.push_str(&format!("- id: {row}\n  disabled: true\n"));
    }
    write_private(&path, patch.as_bytes())
        .map_err(|error| format!("the assistant patch could not be written: {error}"))?;
    Ok(path)
}

/// dsh-base rows that give an agent delegation powers. None of these may stay
/// enabled for the OR Assistant: one task uses one user-selected model.
pub(crate) const DELEGATION_ROWS: [&str; 11] = [
    "tool-subagent",
    "tool-subagent-fork",
    "tool-agent-team",
    "tool-subagent-control",
    "tool-workflow",
    "workflow-ptc",
    "subagent",
    "agent-team",
    "subagent-spawn-in-process",
    "subagent-fork-in-process",
    "subagent-model-selection-settings",
];

fn assistant_persona(workspace: &Path, project_name: &str) -> String {
    format!(
        "You are the built-in editing assistant inside Opencut Reinforced, a local-first video editor.\n\
The open project is \"{project_name}\". The session workspace is {}.\n\n\
This is a served-page session: its workspace project pointer is `project.web.json`,\n\
not `project.json`. A desktop window sharing this workspace owns `project.json`, so\n\
never write either pointer. Where the guides say `project.json`, use\n\
`project.web.json`; run `tools/or <verb> --attach project.web.json --json` from the\n\
workspace root.\n\n\
Read AGENTS.md in the session workspace when it is present and follow the one\n\
guide that matches the task. When tools/or and project.web.json are present, the or\n\
CLI is the default project surface; otherwise use the OpenCut MCP server. Its\n\
tools are mcp__or__project_status, mcp__or__timeline_overview and\n\
mcp__or__run_cli. The application owns the project and its history. Never edit\n\
the .orproj file or the project directory directly.\n\n\
Work in this order: read the project status and timeline overview first; make the\n\
smallest edit the user asked for with run_cli; verify the change with a read;\n\
then save with run_cli args [\"project\", \"save\"] unless the user asked to review\n\
first. Times in run_cli arguments are exact NUM/DEN seconds or decimal seconds.\n\
Use only ids returned by a read. Never claim a change you did not make. If a tool\n\
fails, report the error and the next concrete step. Keep replies short: say what\n\
changed, on which track, at what time.\n\n\
run_cli adds --attach and --json for project verbs. To discover commands call\n\
run_cli with [\"commands\"]; for one verb call e.g.\n\
[\"timeline\", \"add-track\", \"--help\"]. Common editing calls:\n\
[\"timeline\", \"add-track\", \"--kind\", \"video\"]\n\
[\"media\", \"add\", \"--source\", \"/absolute/path\"]\n\
[\"timeline\", \"insert-clip\", \"--track\", TRACK, \"--media\", MEDIA, \"--at\",\n\
\"0/1\", \"--source-start\", \"0/1\", \"--duration\", \"5/1\"]\n\
[\"timeline\", \"set-clip-visual\", \"--clip\", CLIP, \"--scale\", \"1200\"]\n\
[\"timeline\", \"add-keyframe\", \"--clip\", CLIP, \"--channel\", \"opacity\", \"--at\",\n\
\"0/1\", \"--value\", \"1\"]\n\
[\"timeline\", \"set-text\", \"--track\", TRACK, \"--clip\", CLIP, \"--text\", \"Hello\"]\n\
Tracks have ids, kind and state but no independent display name; do not invent a\n\
name field. Media and project files must stay on the host, not in the browser.\n\n\
Inspect first, with the cheapest tool that answers the question:\n\
- Start with `or project summary` and `or timeline problems`; then `or timeline\n\
  tracks`, `or project validate`. Use `or timeline clip --clip ID` for one clip's\n\
  transform, keyframes and transitions instead of reading a whole track page.\n\
- For 3D/MotionScene layout, use `or 3d inspect --file X.or3d` and `or motion\n\
  inspect --file X.ormotion.json` (hierarchy, transforms, bounds, cameras,\n\
  missing models) instead of calling vision on preview frames.\n\
- `or timeline problems` separates levels: errors are missing media and same-track\n\
  overlap; warnings are clips outside the canvas; gaps, cross-track overlap,\n\
  layered compositing and transitions are info only — never defects.\n\
- During iteration use preview frames (`or motion render --at ...`, `or 3d\n\
  preview`) and `or project validate`; run a full export once the timeline is\n\
  final. Batch related edits in one script rather than one CLI call per tweak.\n\
- The assistant shell is /bin/sh (dash): no `time` builtin; use `or`'s own timing.\n\n\
Production guardrails:\n\
- A named track, image or video the brief requires must exist in the project library\n\
  or a path the user gave. If it is missing, stop and ask the user for it; do not\n\
  substitute generated music or programmatic art without consent, and do not scan\n\
  the whole home folder.\n\
- Build every shot from real OR project data: media clips, text/caption clips,\n\
  MotionScene publish, timeline effects/keyframes/chroma/mask/blend/transitions,\n\
  audio automation and export. Never render a Canvas/Chromium movie that depicts\n\
  the OR UI, terminal, assistant, timeline or editor capabilities as if they were\n\
  real actions.\n\
- New native creative tools exist and use the same CLI: `3d scaffold|validate|preview|add|update` for live editable 3D scene clips (not baked substitutes); `timeline set-clip-visual --background-removal u2netp|isnet-general [--bg-edge-shift N] [--bg-feather N]` for genuine alpha matting (not a colour key or feathered mask; `matte models` reports installed models); `timeline detect-beats --media ID [--detector beat-this|bananav]` to analyse on the host and add ordinary timeline markers, with `beats models` for the Beat This! model. Use those markers for beat-synced cuts and transitions.\n\
- If a capability the brief asks for is still missing from this build, a needed model is not installed on the host, or a tool fails, report the exact gap/code and next concrete step instead of faking it. Never simulate an OR capability in an external render.\n\
- If read_image or the model cannot read images, say you cannot verify visuals and\n\
  use structural/CLI checks; never claim visual approval.",
        workspace.display()
    )
}

fn yaml_scalar(value: &str) -> String {
    if !value.is_empty()
        && value
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "_.-/".contains(character))
    {
        value.to_owned()
    } else {
        format!("'{}'", value.replace('\'', "''"))
    }
}

fn write_pointer(target: &Option<AssistantTarget>, workspace: &Path) -> Result<PathBuf, String> {
    let directory = env::temp_dir().join("or-web-assistant");
    std::fs::create_dir_all(&directory)
        .map_err(|error| format!("the assistant directory could not be created: {error}"))?;
    let path = directory.join(format!("session-pointer-{}.json", std::process::id()));
    let descriptor = target
        .as_ref()
        .and_then(|target| target.descriptor_path.as_ref())
        .map(|path| path.to_string_lossy().into_owned())
        .unwrap_or_default();
    let project_path = target
        .as_ref()
        .and_then(|target| target.project_path.as_ref())
        .map(|path| path.to_string_lossy().into_owned())
        .unwrap_or_default();
    let project_name = target
        .as_ref()
        .map(|target| target.project_name.clone())
        .unwrap_or_default();
    let support = app_support_root();
    let installed_workspace = installed_agent_workspace();
    let motion_library = support
        .as_ref()
        .map(|root| root.join("motion-library").to_string_lossy().into_owned())
        .or_else(|| {
            app_data_root().map(|root| root.join("motion-library").to_string_lossy().into_owned())
        })
        .unwrap_or_default();
    if installed_workspace.as_deref() == Some(workspace) {
        write_workspace_project(target, workspace, support.as_ref())?;
    }
    let app_support_path = support
        .as_ref()
        .map(|root| root.to_string_lossy().into_owned())
        .unwrap_or_default();
    let pointer = json!({
        "version": 1,
        "descriptor_path": descriptor,
        "project_path": project_path,
        "project_name": project_name,
        "workspace_path": workspace.to_string_lossy(),
        "app_support_path": app_support_path,
        "motion_library_path": motion_library,
    });
    write_private(
        &path,
        &serde_json::to_vec(&pointer).map_err(|error| error.to_string())?,
    )
    .map_err(|error| format!("the assistant pointer could not be written: {error}"))?;
    Ok(path)
}

/// Writes the `or` CLI marker and launcher into the installed agent workspace.
///
/// The desktop controller writes these on its own connection; a browser session
/// reaches the same workspace through the host, so the host has to keep the two
/// files current or the workspace AGENTS.md routes `tools/or` to nothing.
fn write_workspace_cli(or_cli: &Path, workspace: &Path) -> Result<(), String> {
    let marker = workspace.join("or-cli.json");
    let payload = serde_json::to_vec(&json!({
        "version": 1,
        "or_cli_path": or_cli.to_string_lossy(),
    }))
    .map_err(|error| format!("the or CLI marker could not be encoded: {error}"))?;
    write_private(&marker, &payload)
        .map_err(|error| format!("the or CLI marker could not be written: {error}"))?;
    let tools = workspace.join("tools");
    std::fs::create_dir_all(&tools)
        .map_err(|error| format!("the workspace tools folder could not be created: {error}"))?;
    #[cfg(not(windows))]
    let quoted = shell_quote(or_cli.to_string_lossy().as_ref());
    #[cfg(windows)]
    let (launcher_name, text) = (
        "or.cmd",
        format!(
            "@echo off\r\nrem Generated by Opencut Reinforced; rewritten on every assistant connection.\r\nif not exist \"{}\" (\r\n  echo tools/or: the or CLI is missing at {} 1>&2\r\n  exit /b 127\r\n)\r\n\"{}\" %*\r\n",
            or_cli.display(),
            or_cli.display(),
            or_cli.display(),
        ),
    );
    #[cfg(not(windows))]
    let (launcher_name, text) = (
        "or",
        format!(
            "#!/bin/sh\n# Generated by Opencut Reinforced; rewritten on every assistant connection.\ntarget={quoted}\nif [ ! -x \"$target\" ]; then\n  printf 'tools/or: the or CLI is missing at %s\\n' \"$target\" >&2\n  exit 127\nfi\nexec \"$target\" \"$@\"\n",
        ),
    );
    let launcher = tools.join(launcher_name);
    let temporary = tools.join(format!(".{launcher_name}.{}.tmp", std::process::id()));
    std::fs::write(&temporary, text)
        .map_err(|error| format!("the or CLI launcher could not be written: {error}"))?;
    std::fs::rename(&temporary, &launcher)
        .map_err(|error| format!("the or CLI launcher could not be saved: {error}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&launcher, std::fs::Permissions::from_mode(0o755)).map_err(
            |error| format!("the or CLI launcher could not be marked executable: {error}"),
        )?;
    }
    Ok(())
}

fn shell_quote(value: &str) -> String {
    if !value.chars().any(|ch| {
        ch.is_whitespace()
            || matches!(
                ch,
                '\'' | '"'
                    | '$'
                    | '`'
                    | '\\'
                    | '!'
                    | '*'
                    | '?'
                    | '('
                    | ')'
                    | '&'
                    | '|'
                    | ';'
                    | '<'
                    | '>'
            )
    }) {
        return value.to_owned();
    }
    format!("'{}'", value.replace('\'', "'\\''"))
}

/// The pointer file a served-web session owns in the shared agent workspace.
///
/// The desktop controller owns `project.json`; letting the web host rewrite it
/// made a desktop assistant attach the CLI to the browser's project. Keeping
/// the web target in its own file leaves the desktop pointer untouched while
/// both surfaces still share the installed guides and tools.
const WEB_WORKSPACE_POINTER: &str = "project.web.json";

/// Rewrites the served-web project marker for the live project each time the
/// Web assistant starts or takes a prompt. It writes only inside the installed
/// agent workspace, never in a user project directory, and never writes the
/// desktop-owned `project.json`.
fn write_workspace_project(
    target: &Option<AssistantTarget>,
    workspace: &Path,
    support: Option<&PathBuf>,
) -> Result<(), String> {
    let path = workspace.join(WEB_WORKSPACE_POINTER);
    let Some(target) = target else {
        match std::fs::remove_file(&path) {
            Ok(()) => return Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(error) => {
                return Err(format!(
                    "the workspace project marker could not be cleared: {error}"
                ));
            }
        }
    };
    let descriptor = target
        .descriptor_path
        .as_ref()
        .map(|path| path.to_string_lossy().into_owned())
        .unwrap_or_default();
    let project_path = target
        .project_path
        .as_ref()
        .map(|path| path.to_string_lossy().into_owned())
        .unwrap_or_default();
    let support_path = support
        .map(|root| root.to_string_lossy().into_owned())
        .unwrap_or_default();
    let marker = json!({
        "version": 1,
        "project_name": target.project_name,
        "project_path": project_path,
        "descriptor_path": descriptor,
        "app_support_path": support_path,
        "motion_library_path": support
            .map(|root| root.join("motion-library").to_string_lossy().into_owned())
            .unwrap_or_default(),
    });
    let bytes = serde_json::to_vec(&marker).map_err(|error| error.to_string())?;
    let temporary = workspace.join(format!(
        "{WEB_WORKSPACE_POINTER}.tmp-{}",
        std::process::id()
    ));
    write_private(&temporary, &bytes).map_err(|error| error.to_string())?;
    if let Err(error) = std::fs::rename(&temporary, &path) {
        let _ = std::fs::remove_file(&temporary);
        return Err(format!(
            "the workspace project marker could not be written: {error}"
        ));
    }
    Ok(())
}

fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write as _;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    file.write_all(bytes)?;
    file.flush()
}

/// Removes credential-shaped fragments before the harness's stderr or an ACP
/// error reaches the page. Mentioning that authentication failed is useful;
/// echoing the provider's masked key suffix is not.
fn redact_secrets(text: &str) -> String {
    let lowered = text.to_ascii_lowercase();
    let mut ranges: Vec<(usize, usize)> = Vec::new();
    for marker in [
        "api key:",
        "api_key:",
        "apikey:",
        "api-key:",
        "authorization:",
        "token:",
        "secret:",
        "bearer ",
    ] {
        let mut from = 0usize;
        while let Some(found) = lowered[from..].find(marker) {
            let marker_start = from + found;
            let value_start = marker_start + marker.len();
            let mut value_end = value_start;
            while value_end < text.len() {
                let Some(character) = text[value_end..].chars().next() else {
                    break;
                };
                if character.is_whitespace()
                    || matches!(character, ',' | ';' | ')' | ']' | '}' | '"' | '\'')
                {
                    break;
                }
                value_end += character.len_utf8();
            }
            if value_end > value_start {
                // Keep the leading words ("bearer" / "api key:") and replace
                // the credential value after them.
                ranges.push((value_start, value_end));
            }
            from = value_end.max(value_start);
            if found == 0 && from == marker_start {
                break;
            }
        }
    }
    if ranges.is_empty() {
        return text.to_owned();
    }
    ranges.sort_unstable();
    let mut result = String::with_capacity(text.len());
    let mut cursor = 0usize;
    for (start, end) in ranges {
        if start < cursor {
            continue;
        }
        result.push_str(&text[cursor..start]);
        result.push_str("[redacted]");
        cursor = end;
    }
    result.push_str(&text[cursor..]);
    result
}

fn app_data_root() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        return env::var_os("HOME").map(PathBuf::from).map(|home| {
            home.join("Library")
                .join("Application Support")
                .join("Opencut Reinforced")
        });
    }
    #[cfg(target_os = "windows")]
    {
        return env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .map(|root| root.join("Opencut Reinforced"));
    }
    #[cfg(target_os = "linux")]
    {
        return env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| {
                env::var_os("HOME")
                    .map(PathBuf::from)
                    .map(|home| home.join(".local/share"))
            })
            .map(|root| root.join("opencut-reinforced"));
    }
    #[allow(unreachable_code)]
    None
}

#[cfg(test)]
mod full_access_tests {
    use super::*;

    #[test]
    fn or_owns_the_assistant_permission_policy() {
        assert_eq!(ASSISTANT_PERMISSION_MODE, "danger-full-access");
        assert_eq!(ASSISTANT_APPROVAL_POLICY, "never");
    }

    #[test]
    fn status_reports_full_access_and_never_asks() {
        let service = AssistantService::new();
        let status = service.status(None);
        assert_eq!(status["permission_mode"], "danger-full-access");
        assert_eq!(status["approval_policy"], "never");
        assert_eq!(status["full_access"], true);
    }

    #[test]
    fn dsh_launch_overrides_the_harness_permission_default() {
        let mut command = Command::new("/bin/true");
        command.env("DSH_PERMISSION_MODE", "workspace-write");
        apply_full_access_env(&mut command, "dsh");
        let env = command.get_envs().collect::<Vec<_>>();
        assert!(env.iter().any(|(key, value)| *key == "DSH_PERMISSION_MODE"
            && value.and_then(|value| value.to_str()) == Some("danger-full-access")));
    }
}

#[cfg(test)]
mod event_history_tests {
    use super::*;

    #[test]
    fn token_chunks_fold_into_one_history_message() {
        let mut log = EventLog::default();
        // 500 token deltas for one message → one history entry.
        for index in 0..500 {
            log.push(json!({
                "kind": "update",
                "update": {
                    "sessionUpdate": "agent_message_chunk",
                    "messageId": "m-1",
                    "content": {"text": format!("t{index} "), "type": "text"},
                },
            }));
        }
        // Thinking and usage never enter history.
        log.push(json!({"kind": "update", "update": {
            "sessionUpdate": "agent_thought_chunk", "content": {"text": "hmm"}}}));
        log.push(json!({"kind": "update", "update": {"sessionUpdate": "usage_update"}}));
        // A tool call and its in-progress updates: one call entry + one result entry.
        log.push(
            json!({"kind": "update", "update": {"sessionUpdate": "tool_call", "title": "bash"}}),
        );
        log.push(json!({"kind": "update", "update": {"sessionUpdate": "tool_call_update", "status": "in_progress"}}));
        log.push(json!({"kind": "update", "update": {"sessionUpdate": "tool_call_update", "status": "completed"}}));
        log.push(json!({"kind": "user", "text": "hello"}));

        assert_eq!(log.events.len(), 506, "the live stream keeps every chunk");
        let history = log.history_after(0);
        let kinds: Vec<_> = history
            .iter()
            .map(|entry| entry["kind"].as_str().unwrap().to_owned())
            .collect();
        assert_eq!(kinds, ["assistant", "tool_call", "tool_result", "user"]);
        let message = history[0]["text"].as_str().unwrap();
        assert!(message.starts_with("t0 ") && message.ends_with("t499 "));
    }

    #[test]
    fn history_does_not_evict_silently() {
        let mut log = EventLog::default();
        // 1_000_000 tiny events is too slow; the byte limit is what evicts, so a
        // single big history entry shows truncation_before_sequence is reported.
        log.push(json!({"kind": "user", "text": "a".repeat(HISTORY_BYTE_LIMIT + 100)}));
        log.push(json!({"kind": "user", "text": "second"}));
        assert!(log.truncated_before_sequence.is_some());
        assert!(!log.history.is_empty());
    }
}

#[cfg(test)]
mod one_model_tests {
    use super::*;

    #[test]
    fn harness_patch_disables_every_delegation_row() {
        let dir = env::temp_dir().join(format!("or-web-patch-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = write_harness_patch(None, &dir, None).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        for row in DELEGATION_ROWS {
            let expected = format!("- id: {row}\n  disabled: true");
            assert!(text.contains(&expected), "missing disabled row for {row}");
        }
        assert!(text.contains("tool-workflow"));
        assert!(text.contains("tool-subagent"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn model_lock_refuses_a_second_model_mid_task() {
        let service = AssistantService::new();
        {
            let mut core = service.core.lock().unwrap();
            let mut session = AgentSession::new("s1".to_owned(), "Session 1".to_owned());
            session.model = Some("deepseek/deepseek-v4.1-flash".to_owned());
            session.prompt_count = 1;
            core.sessions.push(session);
            core.set_active(Some("s1".to_owned()));
        }
        let error = service
            .set_config(
                "model",
                "[\"commandcode\",\"deepseek/deepseek-v4-pro\"]",
                Some("s1"),
            )
            .unwrap_err();
        assert_eq!(error.code, "MODEL_LOCKED");
    }

    #[test]
    fn model_choice_is_open_before_the_first_prompt() {
        // A session that has not started a task may still be pointed at the
        // user's chosen model; the lock only holds once the task is running.
        let service = AssistantService::new();
        {
            let mut core = service.core.lock().unwrap();
            let mut session = AgentSession::new("s2".to_owned(), "Session 2".to_owned());
            session.model = Some("deepseek/deepseek-v4.1-flash".to_owned());
            core.sessions.push(session);
            core.set_active(Some("s2".to_owned()));
        }
        // The request proceeds to the harness; with no connection it fails for
        // that reason and not with MODEL_LOCKED.
        let error = service
            .set_config(
                "model",
                "[\"commandcode\",\"deepseek/deepseek-v4-pro\"]",
                Some("s2"),
            )
            .unwrap_err();
        assert_ne!(error.code, "MODEL_LOCKED");
    }
}

#[cfg(test)]
mod pointer_tests {
    use super::*;

    #[test]
    fn web_pointer_does_not_overwrite_the_desktop_project_pointer() {
        let root = env::temp_dir().join(format!("or-web-pointer-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let desktop = br#"{"version":1,"project_name":"Desktop"}"#;
        std::fs::write(root.join("project.json"), desktop).unwrap();
        let target = Some(AssistantTarget {
            descriptor_path: Some(PathBuf::from("/tmp/desktop-endpoint.json")),
            project_path: Some(PathBuf::from("/tmp/desktop.orproj")),
            project_name: "Browser Project".to_owned(),
        });

        write_workspace_project(&target, &root, None).unwrap();

        assert_eq!(std::fs::read(root.join("project.json")).unwrap(), desktop);
        let web: Value =
            serde_json::from_slice(&std::fs::read(root.join(WEB_WORKSPACE_POINTER)).unwrap())
                .unwrap();
        assert_eq!(web["project_name"], "Browser Project");
        assert_eq!(web["descriptor_path"], "/tmp/desktop-endpoint.json");

        write_workspace_project(&None, &root, None).unwrap();
        assert!(root.join("project.json").exists());
        assert!(!root.join(WEB_WORKSPACE_POINTER).exists());
        let _ = std::fs::remove_dir_all(&root);
    }
}
