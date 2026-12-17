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

const EVENT_LIMIT: usize = 1000;
const STDERR_TAIL_LIMIT: usize = 4000;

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
    events: VecDeque<Value>,
}

impl EventLog {
    fn push(&mut self, event: Value) {
        self.sequence = self.sequence.saturating_add(1);
        let mut event = event;
        if let Some(object) = event.as_object_mut() {
            object.insert("sequence".to_owned(), json!(self.sequence));
        }
        self.events.push_back(event);
        while self.events.len() > EVENT_LIMIT {
            self.events.pop_front();
        }
    }

    fn clear(&mut self) {
        self.sequence = 0;
        self.events.clear();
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

#[derive(Default)]
struct Core {
    state: ConnectionState,
    pending: HashMap<i64, mpsc::Sender<Result<Value, String>>>,
    events: EventLog,
    permissions: HashMap<String, Value>,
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
        Self {
            core: Arc::new(Mutex::new(Core::default())),
            next_id: AtomicI64::new(1),
        }
    }

    pub fn status(&self) -> Value {
        let state = self
            .core
            .lock()
            .map(|core| core.state_snapshot())
            .unwrap_or_else(|_| StateSnapshot::unavailable());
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
            "config_options": state.config_options,
            "workspace": state.workspace,
            "project_name": state.project_name,
            "error": state.error,
            "stderr_tail": state.stderr_tail,
            "pid": state.pid,
        })
    }

    pub fn events(&self, after: u64) -> Value {
        let core = match self.core.lock() {
            Ok(core) => core,
            Err(_) => {
                return json!({
                    "events": [],
                    "last_sequence": 0,
                    "running": false,
                    "error": "the assistant state is unavailable",
                });
            }
        };
        json!({
            "events": core.events.after(after),
            "last_sequence": core.events.sequence,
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
        {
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
                return Ok(json!({
                    "running": true,
                    "harness": core.state.selected,
                    "harness_label": core.state.harness_label,
                    "harness_path": core.state.harness_path,
                    "agent_info": core.state.agent_info,
                    "capabilities": core.state.capabilities,
                    "provider": core.state.provider,
                    "model": core.state.model,
                    "overlay_profile": core.state.overlay_profile,
                    "session_id": core.state.session_id,
                    "config_options": core.state.config_options,
                    "workspace": core.state.workspace,
                    "project_name": core.state.project_name,
                    "event_sequence": core.events.sequence,
                }));
            }
        }

        let harness = find_requested_harness(wanted)?;
        let or_cli = find_or_cli().ok_or_else(|| {
            assistant_error(
                "ASSISTANT_OR_CLI_MISSING",
                "The or CLI was not found, so the assistant cannot edit the project. Build it with `cargo build -p or_cli` or set OR_CLI_PATH.",
            )
        })?;
        let workspace = workspace_for(&target);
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
            core.events.clear();
            core.permissions.clear();
            core.pending.clear();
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
            core.state.pid = Some(child.id());
            core.state.stdin = stdin;
            core.state.child = Some(child);
        }
        if let Some(stdout) = stdout {
            spawn_reader(Arc::clone(&self.core), stdout);
        }
        if let Some(stderr) = stderr {
            spawn_stderr(Arc::clone(&self.core), stderr);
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
            core.state.agent_info = initialized.get("agentInfo").cloned();
            core.state.capabilities = initialized.get("agentCapabilities").cloned();
            core.state.session_id = Some(session_id.to_owned());
            core.state.config_options = config_options;
            core.state.connected = true;
            core.state.connecting = false;
            core.state.error = None;
            json!({
                "running": true,
                "harness": core.state.selected,
                "harness_label": core.state.harness_label,
                "harness_path": core.state.harness_path,
                "agent_info": core.state.agent_info,
                "capabilities": core.state.capabilities,
                "provider": core.state.provider,
                "model": core.state.model,
                "overlay_profile": core.state.overlay_profile,
                "session_id": core.state.session_id,
                "config_options": core.state.config_options,
                "workspace": core.state.workspace,
                "project_name": core.state.project_name,
                "event_sequence": core.events.sequence,
            })
        };
        Ok(result)
    }

    pub fn new_session(&self, target: Option<AssistantTarget>) -> Result<Value, FrameError> {
        let (session_id, workspace) = {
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
            (
                core.state.session_id.clone(),
                core.state.workspace.clone().unwrap_or_default(),
            )
        };
        let workspace_path = PathBuf::from(&workspace);
        let pointer = write_pointer(&target, &workspace_path)
            .map_err(|message| assistant_error("ASSISTANT_POINTER_FAILED", &message))?;
        let or_cli = find_or_cli().ok_or_else(|| {
            assistant_error("ASSISTANT_OR_CLI_MISSING", "The or CLI was not found.")
        })?;
        if let Some(session_id) = session_id {
            let _ = self.send_request(
                "session/close",
                json!({"sessionId": session_id}),
                Some(Duration::from_secs(10)),
            );
        }
        let created = self
            .send_request(
                "session/new",
                json!({
                    "cwd": workspace,
                    "mcpServers": [{
                        "name": "or",
                        "command": or_cli.to_string_lossy(),
                        "args": ["mcp", "--pointer", pointer.to_string_lossy()],
                        "env": [],
                    }],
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
        core.state.session_id = Some(session_id.clone());
        core.state.config_options = config_options.clone();
        core.events.clear();
        core.permissions.clear();
        Ok(json!({
            "session_id": session_id,
            "config_options": config_options,
            "event_sequence": core.events.sequence,
        }))
    }

    pub fn prompt(&self, target: Option<AssistantTarget>, text: &str) -> Result<Value, FrameError> {
        let (session_id, workspace) = {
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
            let workspace = core.state.workspace.clone().unwrap_or_default();
            (
                core.state.session_id.clone().ok_or_else(|| {
                    assistant_error("ASSISTANT_NO_SESSION", "The assistant has no session.")
                })?,
                workspace,
            )
        };
        // The pointer is re-read by `or mcp` on every tool call, so rewriting it
        // before each turn is enough for project switches to reach the agent.
        if let Err(message) = write_pointer(&target, &PathBuf::from(&workspace)) {
            return Err(assistant_error("ASSISTANT_POINTER_FAILED", &message));
        }
        let result = self
            .send_request(
                "session/prompt",
                json!({
                    "sessionId": session_id,
                    "prompt": [{"type": "text", "text": text}],
                }),
                None,
            )
            .map_err(|message| assistant_error("ASSISTANT_PROMPT_FAILED", &message))?;
        Ok(json!({"ok": true, "result": result}))
    }

    pub fn cancel(&self) -> Result<Value, FrameError> {
        let (session_id, stdin) = {
            let core = self.core.lock().map_err(|_| {
                assistant_error(
                    "ASSISTANT_STATE_UNAVAILABLE",
                    "the assistant state is unavailable",
                )
            })?;
            let session_id = core.state.session_id.clone().ok_or_else(|| {
                assistant_error("ASSISTANT_NO_SESSION", "The assistant has no session.")
            })?;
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
        Ok(json!({"cancelled": true}))
    }

    pub fn set_config(&self, config_id: &str, value: &str) -> Result<Value, FrameError> {
        let session_id = {
            let core = self.core.lock().map_err(|_| {
                assistant_error(
                    "ASSISTANT_STATE_UNAVAILABLE",
                    "the assistant state is unavailable",
                )
            })?;
            core.state.session_id.clone().ok_or_else(|| {
                assistant_error("ASSISTANT_NO_SESSION", "The assistant has no session.")
            })?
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
        if config_id == "model"
            && let Some((provider, model)) = options
                .iter()
                .find(|option| option.get("id").and_then(Value::as_str) == Some("model"))
                .and_then(|option| option.get("currentValue"))
                .and_then(Value::as_str)
                .and_then(model_selection)
        {
            core.state.provider = Some(provider);
            core.state.model = Some(model);
        }
        core.state.config_options = options.clone();
        Ok(json!({"config_options": options}))
    }

    pub fn answer_permission(
        &self,
        request_id: &Value,
        option_id: Option<&str>,
    ) -> Result<Value, FrameError> {
        let key = request_id.to_string();
        let (original_id, stdin) = {
            let mut core = self.core.lock().map_err(|_| {
                assistant_error(
                    "ASSISTANT_STATE_UNAVAILABLE",
                    "the assistant state is unavailable",
                )
            })?;
            let Some(original) = core.permissions.remove(&key) else {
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

    pub fn close_session(&self) -> Result<Value, FrameError> {
        let session_id = {
            let core = self.core.lock().map_err(|_| {
                assistant_error(
                    "ASSISTANT_STATE_UNAVAILABLE",
                    "the assistant state is unavailable",
                )
            })?;
            core.state.session_id.clone()
        };
        if let Some(session_id) = session_id {
            let _ = self.send_request(
                "session/close",
                json!({"sessionId": session_id}),
                Some(Duration::from_secs(10)),
            );
        }
        let mut core = self.core.lock().map_err(|_| {
            assistant_error(
                "ASSISTANT_STATE_UNAVAILABLE",
                "the assistant state is unavailable",
            )
        })?;
        core.state.session_id = None;
        core.state.config_options.clear();
        core.events.clear();
        Ok(json!({"closed": true}))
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

fn spawn_reader(core: Arc<Mutex<Core>>, stdout: std::process::ChildStdout) {
    let _ = thread::Builder::new()
        .name("or-web-assistant-reader".to_owned())
        .spawn(move || {
            let reader = BufReader::new(stdout);
            for line in reader.lines() {
                let Ok(line) = line else { break };
                handle_line(&core, &line);
            }
            handle_exit(&core);
        });
}

fn spawn_stderr(core: Arc<Mutex<Core>>, stderr: std::process::ChildStderr) {
    let _ = thread::Builder::new()
        .name("or-web-assistant-stderr".to_owned())
        .spawn(move || {
            let reader = BufReader::new(stderr);
            for line in reader.lines() {
                let Ok(line) = line else { break };
                let line = redact_secrets(&line);
                if let Ok(mut core) = core.lock() {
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
                    core.events.push(json!({
                        "kind": "update",
                        "update": params.get("update").cloned().unwrap_or(Value::Null),
                    }));
                }
            }
            "session/request_permission" => {
                let Some(id) = object.get("id").cloned() else {
                    return;
                };
                let key = id.to_string();
                if let Ok(mut core) = core.lock() {
                    core.permissions.insert(key, id);
                    core.events.push(json!({
                        "kind": "permission",
                        "request_id": object.get("id").cloned().unwrap_or(Value::Null),
                        "request": params,
                    }));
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

fn handle_exit(core: &Arc<Mutex<Core>>) {
    let (pending, closing, stderr) = {
        let Ok(mut core) = core.lock() else {
            return;
        };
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
            core.events.push(json!({
                "kind": "exit",
                "stderr": stderr,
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

fn workspace_for(target: &Option<AssistantTarget>) -> PathBuf {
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
    write_private(&path, patch.as_bytes())
        .map_err(|error| format!("the assistant patch could not be written: {error}"))?;
    Ok(path)
}

fn assistant_persona(workspace: &Path, project_name: &str) -> String {
    format!(
        "You are the built-in editing assistant inside Opencut Reinforced, a local-first video editor.\n\
The open project is \"{project_name}\". The session workspace is {}.\n\n\
Read and change the open project through the OpenCut MCP server. Its tools are\n\
mcp__or__project_status, mcp__or__timeline_overview and mcp__or__run_cli.\n\
The application owns the project and its history. Never edit the .orproj file or\n\
the project directory directly.\n\n\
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
[\"timeline\", \"set-clip-visual\", \"--clip\", CLIP, \"--scale\", \"1.2\"]\n\
[\"timeline\", \"add-keyframe\", \"--clip\", CLIP, \"--channel\", \"opacity\", \"--at\",\n\
\"0/1\", \"--value\", \"1\"]\n\
[\"timeline\", \"set-text\", \"--track\", TRACK, \"--clip\", CLIP, \"--text\", \"Hello\"]\n\
Tracks have ids, kind and state but no independent display name; do not invent a\n\
name field. Media and project files must stay on the host, not in the browser.",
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

/// Rewrites the workspace project marker for the live project each time the
/// Web assistant starts or takes a prompt. It writes only inside the installed
/// agent workspace, never in a user project directory.
fn write_workspace_project(
    target: &Option<AssistantTarget>,
    workspace: &Path,
    support: Option<&PathBuf>,
) -> Result<(), String> {
    let path = workspace.join("project.json");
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
    let temporary = workspace.join(format!("project.json.tmp-{}", std::process::id()));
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
