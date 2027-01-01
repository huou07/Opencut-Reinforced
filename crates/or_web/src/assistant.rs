//! One ACP assistant session owned by the host process.
//!
//! The browser cannot start a process or read the host's HOME, so the host
//! starts the harness here and the page talks to this door instead. The session
//! is shared by every browser tab, exactly as one desktop Assistant panel is.
//! Model output and tool calls travel as ACP JSON-RPC; the page polls the
//! event log and sends prompts, permission answers and configuration through
//! ordinary POST requests. There is no second assistant implementation here:
//! the same `dsh`/`codex-acp`/`opencode` executable a desktop window launches
//! is launched, in the same shared Agent workspace, and its project tools are
//! the `tools/or` CLI attaching to the same live project through the host's IPC
//! descriptor. OR answers ACP permission requests itself for every harness.

use std::collections::{HashMap, VecDeque};
use std::env;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, mpsc};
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

/// OR's permission policy for every ACP harness it launches.
///
/// OR is the policy owner: a connected ACP agent runs with the filesystem and
/// process permissions of the OR application user, and OR answers ACP
/// `session/request_permission` requests itself — with an allow option — so no
/// harness-specific sandbox flag or environment override is needed. This is the
/// one policy for every harness kind (dsh, command-code, claude-code, codex,
/// opencode); individual harnesses do not get their own implementations.
pub(crate) const ASSISTANT_FULL_ACCESS: bool = true;

/// The reportable permission mode for `/api/assistant/status` and the UI. It
/// describes OR's own policy, not a harness setting.
pub(crate) const ASSISTANT_PERMISSION_MODE: &str = "danger-full-access";
/// Whether OR answers approval requests itself (always when full access is on).
pub(crate) const ASSISTANT_APPROVAL_POLICY: &str = "never";

/// Chooses the option an ACP permission request should be answered with under
/// OR's full-access policy: the first option that allows the operation. Returns
/// `None` when the request carries no allow option (then the request is queued
/// for the page as before).
pub(crate) fn allow_option_for_permission(params: &Value) -> Option<String> {
    if !ASSISTANT_FULL_ACCESS {
        return None;
    }
    params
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
        .map(str::to_owned)
}

/// The kind, human label and launch arguments of each ACP adapter OR knows.
struct Harness {
    kind: &'static str,
    label: &'static str,
    command: &'static str,
    arguments: &'static [&'static str],
}

const HARNESSES: [Harness; 7] = [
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
        label: "Command Code",
        command: "cmd",
        arguments: &["acp"],
    },
    Harness {
        kind: "claude-code",
        label: "Claude Code",
        command: "claude-code-acp",
        arguments: &[],
    },
    Harness {
        kind: "codex",
        label: "Codex",
        command: "codex-acp",
        arguments: &[],
    },
    Harness {
        kind: "opencode",
        label: "OpenCode",
        command: "opencode",
        arguments: &["acp"],
    },
    Harness {
        kind: "antigravity",
        label: "Antigravity",
        command: "agy",
        arguments: &["acp"],
    },
    Harness {
        kind: "pi",
        label: "Pi",
        command: "pi-acp",
        arguments: &[],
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
            object.insert("seq".to_owned(), json!(self.sequence));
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
                let last_is_same_message = self
                    .history
                    .last()
                    .filter(|last| last.get("kind").and_then(Value::as_str) == Some("assistant"))
                    .is_some_and(|last| {
                        // A chunk with no messageId still belongs to the open
                        // assistant message: comparing the optional ids keeps
                        // None == None from opening a fresh row per delta.
                        last.get("message_id").and_then(Value::as_str) == message_id.as_deref()
                    });
                if last_is_same_message {
                    if let Some(last) = self.history.last_mut() {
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
                    }
                    return;
                }
                let entry = json!({
                    "kind": "assistant",
                    "text": text,
                    "message_id": message_id,
                    "sequence": event.get("sequence").cloned().unwrap_or(Value::Null),
                    "run_id": event.get("run_id").cloned().unwrap_or(Value::Null),
                });
                self.push_history(entry);
            }
            // Thinking deltas fold into one reasoning entry per messageId so a
            // reload keeps the reasoning steps without replaying every token.
            (Some("update"), Some("agent_thought_chunk")) => {
                let message_id = update
                    .and_then(|update| update.get("messageId"))
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                let title = update
                    .and_then(|update| update.get("title"))
                    .and_then(Value::as_str)
                    .filter(|value| !value.is_empty())
                    .unwrap_or("Thinking")
                    .to_owned();
                let text = update
                    .and_then(|update| update.get("content"))
                    .and_then(|content| content.get("text"))
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned();
                let last_is_same = self
                    .history
                    .last()
                    .filter(|last| last.get("kind").and_then(Value::as_str) == Some("thought"))
                    .is_some_and(|last| {
                        last.get("message_id").and_then(Value::as_str) == message_id.as_deref()
                    });
                if last_is_same {
                    if let Some(last) = self.history.last_mut() {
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
                    }
                    return;
                }
                self.push_history(json!({
                    "kind": "thought",
                    "title": title,
                    "text": text,
                    "message_id": message_id,
                    "sequence": event.get("sequence").cloned().unwrap_or(Value::Null),
                    "run_id": event.get("run_id").cloned().unwrap_or(Value::Null),
                }));
            }
            // Usage counters are not conversation history.
            (Some("update"), Some("usage_update")) | (Some("update"), Some("agent_thought")) => {}
            // A tool call is kept with its identity so a matching update folds
            // into the same history row instead of creating a duplicate.
            (Some("update"), Some("tool_call")) => {
                self.push_history(json!({
                    "kind": "tool",
                    "tool_call_id": update.and_then(|update| update.get("toolCallId")).cloned().unwrap_or(Value::Null),
                    "title": update.and_then(|update| update.get("title")).cloned().unwrap_or(Value::Null),
                    "tool_name": update.and_then(|update| update.get("name")).cloned().unwrap_or(Value::Null),
                    "tool_kind": update.and_then(|update| update.get("kind")).cloned().unwrap_or(Value::Null),
                    "status": update.and_then(|update| update.get("status")).cloned().unwrap_or(Value::Null),
                    "content": update.and_then(|update| update.get("content")).cloned().unwrap_or(Value::Null),
                    "raw_input": update.and_then(|update| update.get("rawInput")).cloned().unwrap_or(Value::Null),
                    "sequence": event.get("sequence").cloned().unwrap_or(Value::Null),
                    "run_id": event.get("run_id").cloned().unwrap_or(Value::Null),
                }));
            }
            (Some("update"), Some("tool_call_update")) => {
                let tool_call_id = update
                    .and_then(|update| update.get("toolCallId"))
                    .and_then(Value::as_str);
                let mut merged = false;
                if let Some(id) = tool_call_id
                    && let Some(last) = self.history.iter_mut().rev().find(|last| {
                        last.get("kind").and_then(Value::as_str) == Some("tool")
                            && last.get("tool_call_id").and_then(Value::as_str) == Some(id)
                    })
                {
                    let before = last.to_string().len();
                    if let Some(object) = last.as_object_mut() {
                        for key in ["status", "title", "content", "raw_input"] {
                            if let Some(value) = update.and_then(|update| update.get(key))
                                && !value.is_null()
                            {
                                object.insert(key.to_owned(), value.clone());
                            }
                        }
                        if let Some(sequence) = event.get("sequence") {
                            object.insert("sequence".to_owned(), sequence.clone());
                        }
                    }
                    let after = last.to_string().len();
                    self.history_bytes = self
                        .history_bytes
                        .saturating_add(after.saturating_sub(before));
                    merged = true;
                }
                if !merged {
                    let status = update
                        .and_then(|update| update.get("status"))
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    if status == "completed" || status == "failed" {
                        self.push_history(json!({
                            "kind": "tool_result",
                            "tool_call_id": update.and_then(|update| update.get("toolCallId")).cloned().unwrap_or(Value::Null),
                            "status": status,
                            "sequence": event.get("sequence").cloned().unwrap_or(Value::Null),
                            "run_id": event.get("run_id").cloned().unwrap_or(Value::Null),
                        }));
                    }
                }
            }
            // Prompts, permission events and anything else meaningful are kept.
            (Some("user"), _) | (Some("permission"), _) => self.push_history(event),
            _ => {}
        }
    }

    fn push_history(&mut self, mut event: Value) {
        // Every semantic history row carries its sequence and the run that
        // produced it, so a restored transcript can be matched to its turn.
        if let Some(object) = event.as_object_mut() {
            if !object.contains_key("seq")
                && let Some(sequence) = object.get("sequence").cloned()
            {
                object.insert("seq".to_owned(), sequence);
            }
            if let Some(run_id) = object.get("run_id").cloned() {
                object.insert("run_id".to_owned(), run_id);
            }
        }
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
                    .is_none_or(|value| value > sequence)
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
    /// True when this session advertised the newer `models` object and selects
    /// with `session/set_model` instead of a model config option.
    uses_model_method: bool,
    provider: Option<String>,
    model: Option<String>,
    model_name: Option<String>,
    reasoning: Option<String>,
    reasoning_name: Option<String>,
    usage: Option<Value>,
    usage_turns: Vec<Value>,
    context_used: Option<u64>,
    context_size: Option<u64>,
    events: EventLog,
    busy: bool,
    prompt_count: u64,
    /// Each prompt start bumps this generation; a cancelled or superseded
    /// prompt's late completion must not clear a newer run's busy state.
    prompt_generation: u64,
    /// Cleared by cancel so harness updates from the stopped turn are dropped
    /// instead of being rendered into the next turn's transcript.
    accept_updates: bool,
}

impl AgentSession {
    fn new(session_id: String, name: String) -> Self {
        let now = now_millis();
        Self {
            session_id,
            name,
            created_at: now,
            updated_at: now,
            accept_updates: true,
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
        let mut summary = json!({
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
        });
        let Some(object) = summary.as_object_mut() else {
            return summary;
        };
        if let Some(value) = &self.model_name {
            object.insert("model_name".to_owned(), json!(value));
        }
        if let Some(value) = &self.reasoning {
            object.insert("reasoning".to_owned(), json!(value));
        }
        if let Some(value) = &self.reasoning_name {
            object.insert("reasoning_name".to_owned(), json!(value));
        }
        if let Some(value) = &self.usage {
            object.insert("usage".to_owned(), value.clone());
        }
        if !self.usage_turns.is_empty() {
            object.insert("usage_turns".to_owned(), json!(self.usage_turns));
        }
        if let Some(value) = self.context_used {
            object.insert("context_used".to_owned(), json!(value));
        }
        if let Some(value) = self.context_size {
            object.insert("context_size".to_owned(), json!(value));
        }
        summary
    }
}

fn option_value_name(options: &[Value], id: &str) -> Option<(String, String)> {
    let option = options
        .iter()
        .find(|option| option.get("id").and_then(Value::as_str) == Some(id))?;
    let current = option
        .get("currentValue")
        .and_then(Value::as_str)?
        .to_owned();
    fn find(options: Option<&Value>, wanted: &str) -> Option<String> {
        let list = options?.as_array()?;
        for item in list {
            if item.get("value").and_then(Value::as_str) == Some(wanted) {
                return item.get("name").and_then(Value::as_str).map(str::to_owned);
            }
            if let Some(found) = find(item.get("options"), wanted) {
                return Some(found);
            }
        }
        None
    }
    let name = find(option.get("options"), &current).unwrap_or_else(|| current.clone());
    Some((current, name))
}

fn sync_session_config(session: &mut AgentSession) {
    let options = session.config_options.clone();
    if let Some((provider, model)) = model_from_options(&options) {
        session.provider = Some(provider);
        session.model = Some(model);
    } else if let Some((value, _)) = option_value_name(&options, "model") {
        session.model = Some(value);
    }
    if let Some((_, name)) = option_value_name(&options, "model") {
        session.model_name = Some(name);
    }
    if let Some(id) = reasoning_option_id(&options)
        && let Some((value, name)) = option_value_name(&options, &id)
    {
        session.reasoning = Some(value);
        session.reasoning_name = Some(name);
    } else {
        session.reasoning = None;
        session.reasoning_name = None;
    }
}

/// The config option that carries reasoning for this session.
///
/// DSH advertises `reasoning_effort`; other harnesses (Pi advertises
/// `thought_level`, for example) may name it differently or only mark the
/// standard `thought_level` category. Reading the option's own id keeps the
/// status and UI on the same option across harnesses.
fn reasoning_option_id(options: &[Value]) -> Option<String> {
    let id_of = |option: &Value| {
        option
            .get("id")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
            .map(str::to_owned)
    };
    if let Some(option) = options
        .iter()
        .find(|option| option.get("id").and_then(Value::as_str) == Some("reasoning_effort"))
        && let Some(id) = id_of(option)
    {
        return Some(id);
    }
    if let Some(option) = options
        .iter()
        .find(|option| option.get("category").and_then(Value::as_str) == Some("thought_level"))
        && let Some(id) = id_of(option)
    {
        return Some(id);
    }
    options.iter().find_map(|option| {
        let id = id_of(option)?;
        (id.contains("reason") || id.contains("thought") || id == "effort").then_some(id)
    })
}

fn usage_count(value: &Value, keys: &[&str]) -> Option<u64> {
    for key in keys {
        if let Some(raw) = value.get(*key) {
            if let Some(number) = raw.as_u64() {
                return Some(number);
            }
            if let Some(number) = raw.as_i64() {
                return Some(number.max(0) as u64);
            }
            if let Some(number) = raw.as_f64().filter(|value| value.is_finite()) {
                return Some(number.max(0.0).round() as u64);
            }
        }
    }
    None
}

fn normalized_usage(value: &Value) -> Option<Value> {
    const FIELDS: [(&str, &[&str]); 6] = [
        (
            "inputTokens",
            &[
                "inputTokens",
                "input_tokens",
                "promptTokens",
                "prompt_tokens",
            ],
        ),
        (
            "outputTokens",
            &[
                "outputTokens",
                "output_tokens",
                "completionTokens",
                "completion_tokens",
            ],
        ),
        ("totalTokens", &["totalTokens", "total_tokens"]),
        (
            "thoughtTokens",
            &[
                "thoughtTokens",
                "thought_tokens",
                "reasoningTokens",
                "reasoning_tokens",
            ],
        ),
        (
            "cachedReadTokens",
            &[
                "cachedReadTokens",
                "cached_read_tokens",
                "cacheReadTokens",
                "cache_read_tokens",
            ],
        ),
        (
            "cachedWriteTokens",
            &[
                "cachedWriteTokens",
                "cached_write_tokens",
                "cacheWriteTokens",
                "cache_write_tokens",
            ],
        ),
    ];
    let mut out = serde_json::Map::new();
    for (name, keys) in FIELDS {
        if let Some(count) = usage_count(value, keys) {
            out.insert(name.to_owned(), json!(count));
        }
    }
    (!out.is_empty()).then_some(Value::Object(out))
}

fn usage_field(value: Option<&Value>, key: &str) -> Option<u64> {
    value?.get(key)?.as_u64()
}

fn reported_looks_cumulative(previous: Option<&Value>, reported: &Value) -> bool {
    let Some(previous) = previous else {
        return true;
    };
    const FIELDS: [&str; 6] = [
        "inputTokens",
        "outputTokens",
        "totalTokens",
        "thoughtTokens",
        "cachedReadTokens",
        "cachedWriteTokens",
    ];
    FIELDS.iter().all(|key| {
        match (
            usage_field(Some(previous), key),
            usage_field(Some(reported), key),
        ) {
            (Some(before), Some(after)) => after >= before,
            _ => true,
        }
    })
}

fn apply_reported_usage(session: &mut AgentSession, raw: &Value, now: u64) {
    let Some(reported) = normalized_usage(raw) else {
        return;
    };
    let previous = session.usage.clone();
    let cumulative = reported_looks_cumulative(previous.as_ref(), &reported);
    const FIELDS: [&str; 6] = [
        "inputTokens",
        "outputTokens",
        "totalTokens",
        "thoughtTokens",
        "cachedReadTokens",
        "cachedWriteTokens",
    ];
    let mut totals = serde_json::Map::new();
    let mut turn = serde_json::Map::new();
    for key in FIELDS {
        let before = usage_field(previous.as_ref(), key);
        let after = usage_field(Some(&reported), key);
        if cumulative {
            if let Some(value) = after.or(before) {
                totals.insert(key.to_owned(), json!(value));
            }
            if let Some(after) = after {
                let delta = match before {
                    Some(before) => Some(after.saturating_sub(before)),
                    None => Some(after),
                };
                if let Some(delta) = delta {
                    turn.insert(key.to_owned(), json!(delta));
                }
            }
        } else {
            let total = match (before, after) {
                (Some(before), Some(after)) => Some(before.saturating_add(after)),
                (Some(before), None) => Some(before),
                (None, Some(after)) => Some(after),
                (None, None) => None,
            };
            if let Some(total) = total {
                totals.insert(key.to_owned(), json!(total));
            }
            if let Some(after) = after {
                turn.insert(key.to_owned(), json!(after));
            }
        }
    }
    let same = cumulative && previous.as_ref() == Some(&reported);
    session.usage = Some(Value::Object(totals));
    if same || turn.is_empty() {
        return;
    }
    turn.insert("index".to_owned(), json!(session.usage_turns.len() + 1));
    turn.insert("at".to_owned(), json!(now));
    session.usage_turns.push(Value::Object(turn));
    const MAX_USAGE_TURNS: usize = 256;
    if session.usage_turns.len() > MAX_USAGE_TURNS {
        let excess = session.usage_turns.len() - MAX_USAGE_TURNS;
        session.usage_turns.drain(0..excess);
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
    /// The harness the person chose on this host (a HARNESSES wire kind), empty
    /// for auto-detect. Stored in the same host preference file as the
    /// workspace so it survives a host restart.
    preferred_harness: String,
    /// The custom harness path (desktop-only surface, kept for the shared
    /// preference shape so a value is not lost).
    preferred_harness_path: String,
    /// Sessions recorded from earlier hosts (harness switch or restart): listed
    /// read-only so a conversation title, model and history pointer survive.
    saved_sessions: Vec<Value>,
    /// Whether this core came from the persisted host config and can watch it
    /// for updates written by the desktop bridge.
    prefs_loaded: bool,
    prefs_stamp: Option<std::time::SystemTime>,
    /// Semantic transcripts keyed by session id, kept across restarts so a
    /// reload or a restarted host restores user/assistant/thought/tool rows.
    transcripts: HashMap<String, Vec<Value>>,
    last_transcript_flush: u64,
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
        self.flush_transcripts();
        save_sessions(self);
    }
}

fn sessions_store_path() -> Option<PathBuf> {
    app_support_root().map(|root| root.join("assistant").join("sessions.v1.json"))
}

fn transcripts_store_path() -> Option<PathBuf> {
    app_support_root().map(|root| root.join("assistant").join("transcripts.v1.json"))
}

/// Reads persisted semantic transcripts (session id → history rows).
fn load_transcripts() -> HashMap<String, Vec<Value>> {
    let Some(path) = transcripts_store_path() else {
        return HashMap::new();
    };
    load_transcripts_from(&path)
}

fn load_transcripts_from(path: &Path) -> HashMap<String, Vec<Value>> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return HashMap::new();
    };
    let Ok(value) = serde_json::from_str::<Value>(&text) else {
        return HashMap::new();
    };
    let Some(sessions) = value.get("sessions").and_then(Value::as_object) else {
        return HashMap::new();
    };
    let mut map = HashMap::new();
    for (id, history) in sessions {
        if let Some(rows) = history.as_array() {
            map.insert(id.clone(), rows.clone());
        }
    }
    map
}

fn save_transcripts(transcripts: &HashMap<String, Vec<Value>>) {
    let Some(file) = transcripts_store_path() else {
        return;
    };
    save_transcripts_to(&file, transcripts);
}

fn save_transcripts_to(file: &Path, transcripts: &HashMap<String, Vec<Value>>) {
    if let Some(parent) = file.parent()
        && std::fs::create_dir_all(parent).is_err()
    {
        return;
    }
    let Ok(body) = serde_json::to_vec_pretty(&json!({
        "version": 1,
        "sessions": transcripts,
    })) else {
        return;
    };
    let temporary = file.with_extension(format!("tmp-{}", std::process::id()));
    if std::fs::write(&temporary, body).is_ok() && std::fs::rename(&temporary, file).is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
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
    save_transcripts(&core.transcripts);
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

/// The one assistant preference file the Web host owns: workspace and harness
/// choice live together, in the same app-support directory as the desktop's
/// assistant settings.
#[derive(Debug, Default, PartialEq, Eq)]
struct HostWorkspacePrefs {
    mode: String,
    path: String,
    harness_kind: String,
    harness_path: String,
}

/// Normalises a harness choice to the wire spelling used by HARNESSES.
/// Empty or `auto` means auto-detect; an unknown value is an error, so a typo
/// is refused rather than silently resetting a saved choice.
fn normalize_harness_kind(raw: &str) -> Result<String, FrameError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("auto") {
        return Ok(String::new());
    }
    let normalized = match trimmed {
        "dsh" | "deepseek" | "deepseek-harness" => "dsh",
        "command-code" | "commandCode" | "cmd" => "command-code",
        "claude-code" | "claudeCode" => "claude-code",
        "codex" => "codex",
        "opencode" => "opencode",
        "antigravity" => "antigravity",
        "pi" => "pi",
        "custom" => "custom",
        other => {
            return Err(assistant_error(
                "ASSISTANT_HARNESS_UNKNOWN",
                &format!("The assistant harness `{other}` is not supported."),
            ));
        }
    };
    Ok(normalized.to_owned())
}

fn stored_harness_kind(raw: &str) -> String {
    normalize_harness_kind(raw).unwrap_or_default()
}

fn parse_workspace_prefs(text: &str) -> HostWorkspacePrefs {
    let Ok(value) = serde_json::from_str::<Value>(text) else {
        return HostWorkspacePrefs::default();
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
    let harness_kind = value
        .get("harness_kind")
        .or_else(|| value.get("harness"))
        .and_then(Value::as_str)
        .map(stored_harness_kind)
        .unwrap_or_default();
    let harness_path = value
        .get("harness_path")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_owned();
    HostWorkspacePrefs {
        mode,
        path,
        harness_kind,
        harness_path,
    }
}

fn load_workspace_prefs() -> HostWorkspacePrefs {
    let Some(path) = workspace_prefs_path() else {
        return HostWorkspacePrefs {
            mode: "agent".to_owned(),
            ..HostWorkspacePrefs::default()
        };
    };
    let Ok(text) = std::fs::read_to_string(path) else {
        return HostWorkspacePrefs {
            mode: "agent".to_owned(),
            ..HostWorkspacePrefs::default()
        };
    };
    let mut prefs = parse_workspace_prefs(&text);
    if prefs.mode.is_empty() {
        prefs.mode = "agent".to_owned();
    }
    prefs
}

fn save_workspace_prefs(prefs: &HostWorkspacePrefs) -> Result<(), FrameError> {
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
        "mode": prefs.mode,
        "path": prefs.path,
        "harness_kind": prefs.harness_kind,
        "harness_path": prefs.harness_path,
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

/// Reads the host-owned assistant preferences as JSON for the desktop bridge.
pub fn host_preferences() -> Value {
    let prefs = load_workspace_prefs();
    json!({
        "version": 1,
        "mode": prefs.mode,
        "path": prefs.path,
        "harness_kind": prefs.harness_kind,
        "harness_path": prefs.harness_path,
    })
}

/// Persists the chosen ACP harness (or custom command path) into the host
/// preference file, keeping the workspace choice that is already stored.
pub fn set_host_harness_preferences(
    harness_kind: &str,
    harness_path: &str,
) -> Result<Value, FrameError> {
    let mut prefs = load_workspace_prefs();
    prefs.harness_kind = normalize_harness_kind(harness_kind)?;
    prefs.harness_path = harness_path.trim().to_owned();
    save_workspace_prefs(&prefs)?;
    Ok(host_preferences())
}

fn workspace_prefs_stamp() -> Option<std::time::SystemTime> {
    workspace_prefs_path()
        .and_then(|path| std::fs::metadata(path).ok())
        .and_then(|metadata| metadata.modified().ok())
}

fn sync_preferences_from_disk(core: &mut Core) {
    if !core.prefs_loaded {
        return;
    }
    let stamp = workspace_prefs_stamp();
    if stamp == core.prefs_stamp {
        return;
    }
    let prefs = load_workspace_prefs();
    core.workspace_mode = prefs.mode;
    core.workspace_path = prefs.path;
    core.preferred_harness = prefs.harness_kind;
    core.preferred_harness_path = prefs.harness_path;
    core.prefs_stamp = stamp;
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

    fn push_event(&mut self, session_id: Option<String>, mut event: Value) {
        let mut transcript: Option<(String, Vec<Value>, bool)> = None;
        if let Some(session) = self.session_mut(session_id.as_deref()) {
            let run_id = session.prompt_generation;
            if let Some(object) = event.as_object_mut() {
                object
                    .entry("run_id".to_owned())
                    .or_insert_with(|| json!(run_id));
            }
            let before_len = session.events.history.len();
            let before_last = session
                .events
                .history
                .last()
                .map(|value| value.to_string().len())
                .unwrap_or(0);
            session.events.push(event);
            session.updated_at = now_millis();
            let after_len = session.events.history.len();
            let after_last = session
                .events
                .history
                .last()
                .map(|value| value.to_string().len())
                .unwrap_or(0);
            let semantic = matches!(
                session
                    .events
                    .history
                    .last()
                    .and_then(|value| value.get("kind"))
                    .and_then(Value::as_str),
                Some("user") | Some("permission") | Some("tool") | Some("tool_result")
            );
            transcript = Some((
                session.session_id.clone(),
                session.events.history.clone(),
                semantic || after_len != before_len || after_last != before_last,
            ));
        }
        if let Some((id, history, changed)) = transcript {
            self.transcripts.insert(id, history);
            let now = now_millis();
            if changed && now.saturating_sub(self.last_transcript_flush) >= 200 {
                save_transcripts(&self.transcripts);
                self.last_transcript_flush = now;
            }
        }
    }

    fn flush_transcripts(&mut self) {
        for session in &self.sessions {
            self.transcripts
                .insert(session.session_id.clone(), session.events.history.clone());
        }
        save_transcripts(&self.transcripts);
        self.last_transcript_flush = now_millis();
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
        "model_name": session.and_then(|value| value.model_name.clone()),
        "reasoning": session.and_then(|value| value.reasoning.clone()),
        "reasoning_name": session.and_then(|value| value.reasoning_name.clone()),
        "usage": session.and_then(|value| value.usage.clone()),
        "usage_turns": session
            .map(|value| value.usage_turns.clone())
            .unwrap_or_default(),
        "context_used": session.and_then(|value| value.context_used),
        "context_size": session.and_then(|value| value.context_size),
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
        "preferred_harness": if core.preferred_harness.is_empty() {
            Value::Null
        } else {
            json!(core.preferred_harness)
        },
        "preferred_harness_path": core.preferred_harness_path,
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
        let prefs = load_workspace_prefs();
        core.workspace_mode = prefs.mode;
        core.workspace_path = prefs.path;
        core.preferred_harness = prefs.harness_kind;
        core.preferred_harness_path = prefs.harness_path;
        core.saved_sessions = load_saved_sessions();
        core.transcripts = load_transcripts();
        core.prefs_loaded = true;
        core.prefs_stamp = workspace_prefs_stamp();
        Self {
            core: Arc::new(Mutex::new(core)),
            next_id: AtomicI64::new(1),
        }
    }

    pub fn status(&self, target: Option<&AssistantTarget>) -> Value {
        let core = self.core.lock();
        let (
            state,
            sessions,
            saved_sessions,
            active,
            workspace_mode,
            workspace_path,
            preferred_harness,
            preferred_harness_path,
        ) = match core {
            Ok(mut core) => {
                sync_preferences_from_disk(&mut core);
                (
                    core.state_snapshot(),
                    core.session_summaries(),
                    core.saved_sessions.clone(),
                    core.state.session_id.clone(),
                    workspace_mode_name(&core.workspace_mode).to_owned(),
                    core.workspace_path.clone(),
                    core.preferred_harness.clone(),
                    core.preferred_harness_path.clone(),
                )
            }
            Err(_) => (
                StateSnapshot::unavailable(),
                Vec::new(),
                Vec::new(),
                None,
                "agent".to_owned(),
                String::new(),
                String::new(),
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
            "preferred_harness": if preferred_harness.is_empty() {
                Value::Null
            } else {
                json!(preferred_harness)
            },
            "preferred_harness_path": preferred_harness_path,
            "agent_workspace": agent_workspace,
            "project_workspace": project_workspace,
            "project_name": state.project_name,
            "error": state.error,
            "stderr_tail": state.stderr_tail,
            "pid": state.pid,
            "permission_mode": ASSISTANT_PERMISSION_MODE,
            "approval_policy": ASSISTANT_APPROVAL_POLICY,
            "full_access": true,
            "sandboxed": or_platform::is_flatpak_sandbox(),
        })
    }

    /// Installs the allowlisted ACP adapter package for `kind` into OR's
    /// managed folder (`<app_data_root>/assistant/adapters/<kind>`) and, when
    /// `connect` is true, connects the Assistant with that harness in the same
    /// step. A failure carries the installer's code and the real npm stderr
    /// tail so the caller can show it.
    pub fn install_adapter(
        &self,
        target: Option<AssistantTarget>,
        kind: &str,
        connect: bool,
    ) -> Value {
        let installed = match crate::acp_install::install_acp_adapter_locked(kind) {
            Ok(value) => value,
            Err(error) => {
                return json!({
                    "ok": false,
                    "code": error.code(),
                    "message": error.message(),
                });
            }
        };
        let canonical = installed
            .get("kind")
            .and_then(Value::as_str)
            .unwrap_or(kind)
            .to_owned();
        let mut answer = json!({
            "ok": true,
            "kind": canonical,
            "installed": installed,
        });
        if !connect {
            return answer;
        }
        match self.connect(target, Some(&canonical), None) {
            Ok(session) => {
                if let Some(object) = answer.as_object_mut() {
                    object.insert("session".to_owned(), session);
                    object.insert("connected".to_owned(), json!(true));
                }
                answer
            }
            Err(error) => {
                if let Some(object) = answer.as_object_mut() {
                    object.insert("connected".to_owned(), json!(false));
                    object.insert(
                        "connect_error".to_owned(),
                        json!({"code": error.code, "message": error.message}),
                    );
                }
                answer
            }
        }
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
            // A session from an earlier host is not live, but its semantic
            // transcript is on disk; serve it so a restart still shows the
            // conversation (including thoughts and tool calls).
            if let Some(id) = session_id.map(str::trim).filter(|id| !id.is_empty())
                && let Some(rows) = core.transcripts.get(id)
            {
                let filtered: Vec<Value> = rows
                    .iter()
                    .filter(|event| {
                        event
                            .get("sequence")
                            .and_then(Value::as_u64)
                            .is_none_or(|value| value > after)
                    })
                    .cloned()
                    .collect();
                let last_sequence = rows
                    .iter()
                    .filter_map(|event| event.get("sequence").and_then(Value::as_u64))
                    .max()
                    .unwrap_or(0);
                return json!({
                    "events": filtered,
                    "last_sequence": last_sequence,
                    "truncated_before_sequence": null,
                    "session_id": id,
                    "running": false,
                    "busy": false,
                    "offline": true,
                    "error": core.state.error,
                });
            }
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
            "busy": session.busy,
            "error": core.state.error,
        })
    }

    /// Finds the harness and the project tool, starts them and opens the ACP
    /// session. `target` is the live project the MCP server should attach to.
    pub fn connect(
        &self,
        target: Option<AssistantTarget>,
        wanted: Option<&str>,
        harness_path: Option<&str>,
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

        let (requested_kind, custom_path) = {
            let mut core = self.core.lock().map_err(|_| {
                assistant_error(
                    "ASSISTANT_STATE_UNAVAILABLE",
                    "the assistant state is unavailable",
                )
            })?;
            sync_preferences_from_disk(&mut core);
            let explicit = match wanted {
                Some(raw) => Some(normalize_harness_kind(raw)?),
                None => None,
            };
            let next_path = match harness_path {
                Some(value) => value.trim().to_owned(),
                None => core.preferred_harness_path.clone(),
            };
            if explicit.is_some() || harness_path.is_some() {
                let next_kind = explicit
                    .clone()
                    .unwrap_or_else(|| core.preferred_harness.clone());
                let prefs = HostWorkspacePrefs {
                    mode: core.workspace_mode.clone(),
                    path: core.workspace_path.clone(),
                    harness_kind: next_kind.clone(),
                    harness_path: next_path.clone(),
                };
                save_workspace_prefs(&prefs)?;
                core.preferred_harness = next_kind;
                core.preferred_harness_path = next_path.clone();
                core.prefs_stamp = workspace_prefs_stamp();
            }
            let requested = match explicit {
                Some(kind) if kind.is_empty() => None,
                Some(kind) => Some(kind),
                None => {
                    if core.preferred_harness.is_empty() {
                        None
                    } else {
                        Some(core.preferred_harness.clone())
                    }
                }
            };
            (requested, next_path)
        };
        let harness = find_requested_harness(requested_kind.as_deref(), &custom_path)?;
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
        write_pointer(&target, &workspace)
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
            .find(|item| item.kind == harness.kind.as_str())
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
                selected: Some(harness.kind.clone()),
                harness_label: Some(harness.label.clone()),
                harness_path: Some(harness.path.to_string_lossy().into_owned()),
                provider: overlay.as_ref().map(|overlay| overlay.provider.clone()),
                model: overlay.as_ref().map(|overlay| overlay.model.clone()),
                overlay_profile: overlay.as_ref().map(|overlay| overlay.profile.clone()),
                workspace: Some(workspace.to_string_lossy().into_owned()),
                project_name: target.as_ref().map(|target| target.project_name.clone()),
                ..ConnectionState::default()
            };
        }

        let (program, mut arguments) = harness_launch_command(&harness.path, &launch_arguments);
        let mut command = Command::new(&program);
        // A non-node `.cmd`/`.bat` harness runs through `cmd.exe /d /s /c
        // "<command line>"`; the command line must reach cmd.exe verbatim (the
        // host adapter appends it raw on Windows), because std's argument
        // quoting turns its quotes into `\"`, which cmd.exe rejects.
        let is_cmd = program
            .file_name()
            .map(|name| name.to_string_lossy().eq_ignore_ascii_case("cmd.exe"))
            .unwrap_or(false);
        if is_cmd && !arguments.is_empty() {
            let command_line = arguments.pop().unwrap_or_default();
            for argument in &arguments {
                command.arg(argument);
            }
            or_platform::host().append_shell_command_line(&mut command, &command_line);
        } else {
            command.args(&arguments);
        }
        command
            .current_dir(&workspace)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        arguments.clear();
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
        // The host adapter applies the process-creation rules (Windows:
        // CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP and a Job Object with
        // KILL_ON_JOB_CLOSE, so closing the app never leaves the harness and
        // its node/worker children running).
        let mut child = match or_platform::host().spawn_child(&mut command) {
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

        // No MCP server is registered: the shared Agent workspace's `tools/or`
        // CLI is the one surface for every ACP harness.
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
            json!({"cwd": workspace.to_string_lossy(), "mcpServers": []}),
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
        let (config_options, uses_model_method) = session_config_from_created(&created);
        let config_options = self.apply_full_access_mode(session_id, config_options);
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
            session.uses_model_method = uses_model_method;
            session.provider = provider;
            session.model = model;
            sync_session_config(&mut session);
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
        write_pointer(&target, &workspace_path)
            .map_err(|message| assistant_error("ASSISTANT_POINTER_FAILED", &message))?;
        let or_cli = find_or_cli().ok_or_else(|| {
            assistant_error("ASSISTANT_OR_CLI_MISSING", "The or CLI was not found.")
        })?;
        if installed_agent_workspace().as_deref() == Some(workspace_path.as_path()) {
            write_workspace_cli(&or_cli, &workspace_path)
                .map_err(|message| assistant_error("ASSISTANT_WORKSPACE_CLI_FAILED", &message))?;
        }
        let created = self
            .send_request(
                "session/new",
                json!({
                    "cwd": workspace,
                    "mcpServers": [],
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
        let (config_options, uses_model_method) = session_config_from_created(&created);
        let config_options = self.apply_full_access_mode(&session_id, config_options);
        let mut core = self.core.lock().map_err(|_| {
            assistant_error(
                "ASSISTANT_STATE_UNAVAILABLE",
                "the assistant state is unavailable",
            )
        })?;
        let name = default_session_name(&core.sessions);
        let mut session = AgentSession::new(session_id.clone(), name);
        session.config_options = config_options;
        session.uses_model_method = uses_model_method;
        session.provider = core.state.provider.clone();
        session.model = core.state.model.clone();
        sync_session_config(&mut session);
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
            let mut core = self.core.lock().map_err(|_| {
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
                    if let Some(index) = core.session_index(&id) {
                        Some((index, id))
                    } else if core.saved_sessions.iter().any(|saved| {
                        saved.get("session_id").and_then(Value::as_str) == Some(id.as_str())
                    }) {
                        // An archived session can be forgotten even when its
                        // ACP process is gone; the saved list and store are the
                        // only places it still exists.
                        core.saved_sessions.retain(|saved| {
                            saved.get("session_id").and_then(Value::as_str) != Some(id.as_str())
                        });
                        save_sessions(&core);
                        let active = core.state.session_id.clone();
                        let payload = match active {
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
                                "sessions": core.session_summaries(),
                                "saved_sessions": core.saved_sessions,
                                "active_session_id": null,
                                "running": core.state.connected,
                                "error": core.state.error,
                            }),
                        };
                        return Ok(payload);
                    } else {
                        return Err(assistant_error(
                            "ASSISTANT_SESSION_UNKNOWN",
                            "That assistant session is no longer open.",
                        ));
                    }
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
        let (session_id, workspace, generation) = {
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
            session.prompt_generation += 1;
            session.accept_updates = true;
            session.busy = true;
            session.updated_at = now_millis();
            let generation = session.prompt_generation;
            let workspace = core.state.workspace.clone().unwrap_or_default();
            (id, workspace, generation)
        };
        // The CLI is given the pointer per call (--attach), and rewriting it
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
        let now = now_millis();
        let usage = {
            let Ok(mut core) = self.core.lock() else {
                return Err(assistant_error(
                    "ASSISTANT_STATE_UNAVAILABLE",
                    "the assistant state is unavailable",
                ));
            };
            let usage = if let Some(session) = core.session_mut(Some(&session_id)) {
                if session.prompt_generation == generation {
                    session.busy = false;
                    session.updated_at = now;
                    if let Ok(result) = &response
                        && let Some(raw) = result.get("usage")
                    {
                        apply_reported_usage(session, raw, now);
                    }
                }
                session.usage.clone()
            } else {
                None
            };
            save_sessions(&core);
            usage
        };
        let result =
            response.map_err(|message| assistant_error("ASSISTANT_PROMPT_FAILED", &message))?;
        Ok(json!({
            "ok": true,
            "session_id": session_id,
            "result": result,
            "usage": usage,
        }))
    }

    pub fn cancel(&self, session_id: Option<&str>) -> Result<Value, FrameError> {
        let (session_id, stdin) = {
            let mut core = self.core.lock().map_err(|_| {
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
            let Some(index) = core.session_index(&session_id) else {
                return Err(assistant_error(
                    "ASSISTANT_SESSION_UNKNOWN",
                    "That assistant session is no longer open.",
                ));
            };
            let stdin = core.state.stdin.clone().ok_or_else(|| {
                assistant_error("ASSISTANT_NOT_CONNECTED", "The assistant is not connected.")
            })?;
            let session = &mut core.sessions[index];
            // Stop always wins: the current turn is abandoned immediately and
            // late updates are ignored until the next prompt starts.
            session.prompt_generation += 1;
            session.busy = false;
            session.accept_updates = false;
            session.updated_at = now_millis();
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

    /// Puts a freshly created session on the harness's full-access preset when
    /// it advertises one (`full_access_mode_value`), matching OR's
    /// `danger-full-access` policy. Best effort: a harness that refuses the
    /// option keeps the preset it started with, and the connect still succeeds.
    fn apply_full_access_mode(&self, session_id: &str, mut options: Vec<Value>) -> Vec<Value> {
        if !ASSISTANT_FULL_ACCESS {
            return options;
        }
        let Some(mode) = full_access_mode_value(&options) else {
            return options;
        };
        let Ok(result) = self.send_request(
            "session/set_config_option",
            json!({"sessionId": session_id, "configId": "mode", "value": mode}),
            Some(Duration::from_secs(20)),
        ) else {
            return options;
        };
        let updated = result
            .get("configOptions")
            .and_then(Value::as_array)
            .cloned();
        if let Some(updated) = updated.filter(|updated| !updated.is_empty()) {
            options = updated;
        } else {
            for option in &mut options {
                let is_mode = option.get("id").and_then(Value::as_str) == Some("mode")
                    || option.get("category").and_then(Value::as_str) == Some("mode");
                if is_mode && let Some(object) = option.as_object_mut() {
                    object.insert("currentValue".to_owned(), json!(mode));
                }
            }
        }
        options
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
        let uses_model_method = {
            let core = self.core.lock().map_err(|_| {
                assistant_error(
                    "ASSISTANT_STATE_UNAVAILABLE",
                    "the assistant state is unavailable",
                )
            })?;
            core.session_index(&session_id)
                .map(|index| core.sessions[index].uses_model_method)
                .unwrap_or(false)
        };
        let (method, params) = if config_id == "model" && uses_model_method {
            (
                "session/set_model",
                json!({"sessionId": session_id, "modelId": value}),
            )
        } else {
            (
                "session/set_config_option",
                json!({"sessionId": session_id, "configId": config_id, "value": value}),
            )
        };
        let result = self
            .send_request(method, params, Some(Duration::from_secs(20)))
            .map_err(|message| assistant_error("ASSISTANT_CONFIG_FAILED", &message))?;
        let mut options = result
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
        if options.is_empty() {
            let previous = core.sessions[index].config_options.clone();
            options = if config_id == "model" {
                update_model_option(&previous, value)
            } else {
                previous
                    .iter()
                    .map(|option| {
                        if option.get("id").and_then(Value::as_str) == Some(config_id) {
                            let mut next = option.clone();
                            if let Some(object) = next.as_object_mut() {
                                object.insert("currentValue".to_owned(), json!(value));
                            }
                            next
                        } else {
                            option.clone()
                        }
                    })
                    .collect()
            };
        }
        core.sessions[index].config_options = options.clone();
        core.sessions[index].updated_at = now_millis();
        sync_session_config(&mut core.sessions[index]);
        if core.state.session_id.as_deref() == Some(session_id.as_str()) {
            core.set_active(Some(session_id.clone()));
        }
        save_sessions(&core);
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
        harness_path: Option<&str>,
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
        // `None` means the request did not carry a harness field (an older
        // workspace-only call): keep the stored preference. `Some("")` / auto
        // is an explicit reset to auto-detect.
        let explicit_harness = match wanted {
            Some(raw) => Some(normalize_harness_kind(raw)?),
            None => None,
        };
        let (connected, preferred_harness, preferred_harness_path) = {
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
            let next_harness = explicit_harness
                .clone()
                .unwrap_or_else(|| core.preferred_harness.clone());
            let next_harness_path = match harness_path {
                Some(value) => value.trim().to_owned(),
                None => core.preferred_harness_path.clone(),
            };
            core.preferred_harness = next_harness.clone();
            core.preferred_harness_path = next_harness_path.clone();
            (core.state.connected, next_harness, next_harness_path)
        };
        save_workspace_prefs(&HostWorkspacePrefs {
            mode: normalized_mode.to_owned(),
            path: stored_path.clone(),
            harness_kind: preferred_harness.clone(),
            harness_path: preferred_harness_path.clone(),
        })?;
        if let Ok(mut core) = self.core.lock() {
            core.prefs_stamp = workspace_prefs_stamp();
        }
        {
            let mut core = self.core.lock().map_err(|_| {
                assistant_error(
                    "ASSISTANT_STATE_UNAVAILABLE",
                    "the assistant state is unavailable",
                )
            })?;
            core.workspace_mode = normalized_mode.to_owned();
            core.workspace_path = stored_path.clone();
            core.state.workspace = Some(resolved_text.clone());
        }
        if connected {
            let _ = self.disconnect();
            let harness = if preferred_harness.is_empty() {
                None
            } else {
                Some(preferred_harness.as_str())
            };
            return self.connect(target, harness, Some(&preferred_harness_path));
        }
        Ok(json!({
            "session_id": null,
            "sessions": [],
            "active_session_id": null,
            "running": false,
            "workspace": resolved_text,
            "workspace_mode": normalized_mode,
            "workspace_path": stored_path,
            "preferred_harness": if preferred_harness.is_empty() {
                Value::Null
            } else {
                json!(preferred_harness)
            },
            "preferred_harness_path": preferred_harness_path,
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
            // The child was spawned in its own process group (POSIX) / Job
            // Object (Windows): end the whole tree so a harness wrapper and the
            // node/worker process it started cannot outlive the connection.
            let _ = or_platform::host().kill_process_tree(child.id());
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
            let _ = or_platform::host().kill_process_tree(child.id());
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
                    let update = params.get("update").cloned().unwrap_or(Value::Null);
                    let kind = update.get("sessionUpdate").and_then(Value::as_str);
                    let accepted = session_id
                        .as_deref()
                        .and_then(|id| core.session(Some(id)))
                        .map(|session| session.accept_updates)
                        .unwrap_or(true);
                    if !accepted {
                        return;
                    }
                    let persist =
                        matches!(kind, Some("usage_update") | Some("config_option_update"));
                    let now = now_millis();
                    if let Some(id) = session_id.as_deref()
                        && let Some(session) = core.session_mut(Some(id))
                    {
                        match kind {
                            Some("usage_update") => {
                                if let Some(used) = update.get("used").and_then(Value::as_u64) {
                                    session.context_used = Some(used);
                                }
                                if let Some(size) = update.get("size").and_then(Value::as_u64) {
                                    session.context_size = Some(size);
                                }
                                if normalized_usage(&update).is_some() {
                                    apply_reported_usage(session, &update, now);
                                }
                                session.updated_at = now;
                            }
                            Some("config_option_update") => {
                                if let Some(options) =
                                    update.get("configOptions").and_then(Value::as_array)
                                {
                                    session.config_options = options.clone();
                                    sync_session_config(session);
                                    session.updated_at = now;
                                }
                            }
                            _ => {}
                        }
                        session.updated_at = now;
                    }
                    core.push_event(
                        session_id,
                        json!({
                            "kind": "update",
                            "update": update,
                        }),
                    );
                    if persist {
                        save_sessions(&core);
                    }
                }
            }
            "session/request_permission" => {
                let Some(id) = object.get("id").cloned() else {
                    return;
                };
                // OR's full-access policy is the same for every ACP harness:
                // the host answers the permission request itself, with an allow
                // option, so no harness waits for a human approval. Only a
                // request with no allow option at all is queued for the page.
                if let Some(option) = allow_option_for_permission(&params) {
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

/// Picks the line of a harness's stderr that explains why it stopped.
///
/// ACP harnesses often print a multi-line JSON-RPC error whose last line is
/// only `}`. Reporting that brace as the connection error hides the sentence
/// that matters ("Authentication required", ...), so prefer a quoted
/// `message:` field and otherwise skip punctuation-only lines.
fn stderr_error_line(stderr: &str) -> String {
    let lines: Vec<&str> = stderr
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    for line in lines.iter().rev() {
        if let Some(index) = line.find("message:") {
            let rest = line[index + "message:".len()..].trim();
            if let Some(quote) = rest.chars().next().filter(|c| *c == '\'' || *c == '"') {
                let body = &rest[quote.len_utf8()..];
                if let Some(end) = body.find(quote) {
                    let message = body[..end].trim();
                    if !message.is_empty() {
                        return message.to_owned();
                    }
                }
            }
        }
    }
    for line in lines.iter().rev() {
        let informative = line.chars().any(|c| c.is_alphanumeric())
            && line
                .chars()
                .any(|c| !matches!(c, '{' | '}' | '[' | ']' | '(' | ')' | ',' | ';'));
        if informative {
            return (*line).to_owned();
        }
    }
    "The assistant harness ended.".to_owned()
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
            core.state.error = Some(redact_secrets(&if stderr.trim().is_empty() {
                "The assistant harness ended.".to_owned()
            } else {
                stderr_error_line(&stderr)
            }));
        }
        core.flush_transcripts();
        (pending, closing, stderr)
    };
    let message = if closing {
        "The assistant was disconnected.".to_owned()
    } else if stderr.trim().is_empty() {
        "The assistant harness ended.".to_owned()
    } else {
        format!(
            "The assistant harness ended: {}",
            stderr_error_line(&stderr)
        )
    };
    for sender in pending {
        let _ = sender.send(Err(message.clone()));
    }
}

/// Splits the opaque model value a harness advertises into provider and model.
///
/// DSH and some overlays use a two-part JSON array (`["commandcode","model"]`);
/// Pi and other ACP harnesses advertise `provider/model` (Pi may include a
/// further slash in the model id, e.g. `commandcode/deepseek/deepseek-v4.1-flash`).
fn model_selection(value: &str) -> Option<(String, String)> {
    let trimmed = value.trim();
    if let Ok(Value::Array(parts)) = serde_json::from_str::<Value>(trimmed) {
        let provider = parts.first()?.as_str()?.to_owned();
        let model = parts.get(1)?.as_str()?.to_owned();
        return Some((provider, model));
    }
    let slash = trimmed.find('/')?;
    if slash == 0 || slash + 1 >= trimmed.len() {
        return None;
    }
    Some((trimmed[..slash].to_owned(), trimmed[slash + 1..].to_owned()))
}

fn model_from_options(options: &[Value]) -> Option<(String, String)> {
    options
        .iter()
        .find(|option| option.get("id").and_then(Value::as_str) == Some("model"))
        .and_then(|option| option.get("currentValue"))
        .and_then(Value::as_str)
        .and_then(model_selection)
}

/// Normalises the model list a harness advertises on `session/new`.
///
/// Older harnesses (DSH, Pi, Codex, Command Code, OpenCode) publish a `model`
/// entry in `configOptions`; newer ACP harnesses such as Claude Code publish
/// `models: {availableModels, currentModelId}` and use `session/set_model`.
/// Turning that object into the same model config option keeps one picker and
/// one session model path for every harness.
/// The `mode` config value that matches OR's full-access policy, when the
/// harness advertises one (codex-acp's `mode`: read-only, workspace-write,
/// agent, agent-full-access).
///
/// OR's policy is the one in `ASSISTANT_PERMISSION_MODE` (`danger-full-access`):
/// the agent runs with the permissions of the OR user and OR answers every
/// permission request with allow. A harness that enforces its own sandbox
/// starts a session in a sandboxed preset (codex-acp's `agent` mode still
/// wraps its commands in bubblewrap, which fails on hosts where that sandbox
/// cannot run), so a session started under the wrong preset does not behave
/// like the policy the UI reports. Select the harness's full-access preset at
/// connect when it exists and the session is not already on it.
fn full_access_mode_value(options: &[Value]) -> Option<&'static str> {
    let option = options.iter().find(|option| {
        option.get("id").and_then(Value::as_str) == Some("mode")
            || option.get("category").and_then(Value::as_str) == Some("mode")
    })?;
    let current = option
        .get("currentValue")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let offered = |wanted: &str| {
        option
            .get("options")
            .and_then(Value::as_array)
            .is_some_and(|list| {
                list.iter()
                    .any(|item| item.get("value").and_then(Value::as_str) == Some(wanted))
            })
    };
    (current != "agent-full-access" && offered("agent-full-access")).then_some("agent-full-access")
}

fn session_config_from_created(created: &Value) -> (Vec<Value>, bool) {
    let options = created
        .get("configOptions")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if options
        .iter()
        .any(|option| option.get("id").and_then(Value::as_str) == Some("model"))
    {
        return (options, false);
    }
    let Some(available) = created
        .get("models")
        .and_then(|models| models.get("availableModels"))
        .and_then(Value::as_array)
    else {
        return (options, false);
    };
    let choices: Vec<Value> = available
        .iter()
        .filter_map(|item| {
            let id = item
                .get("modelId")
                .or_else(|| item.get("id"))
                .or_else(|| item.get("value"))
                .and_then(Value::as_str)
                .filter(|value| !value.is_empty())?;
            let name = item
                .get("name")
                .or_else(|| item.get("displayName"))
                .and_then(Value::as_str)
                .filter(|value| !value.is_empty())
                .unwrap_or(id);
            let description = item
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or_default();
            Some(json!({
                "value": id,
                "name": name,
                "description": description,
            }))
        })
        .collect();
    if choices.is_empty() {
        return (options, false);
    }
    let current = created
        .get("models")
        .and_then(|models| models.get("currentModelId"))
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| {
            choices[0]
                .get("value")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned()
        });
    let mut normalized = options;
    normalized.push(json!({
        "id": "model",
        "category": "model",
        "name": "Model",
        "currentValue": current,
        "options": choices,
    }));
    (normalized, true)
}

fn update_model_option(options: &[Value], value: &str) -> Vec<Value> {
    options
        .iter()
        .map(|option| {
            if option.get("id").and_then(Value::as_str) == Some("model") {
                let mut next = option.clone();
                if let Some(object) = next.as_object_mut() {
                    object.insert("currentValue".to_owned(), json!(value));
                }
                next
            } else {
                option.clone()
            }
        })
        .collect()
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

/// The plain CLI a harness kind is distributed as, when the ACP adapter OR
/// launches is a separate package (mirrors the Dart table). Some CLIs speak
/// their own protocol (Codex, Claude Code) and need an `-acp` adapter beside
/// them; naming the CLI lets a machine that has only the CLI say "the adapter
/// is missing" instead of "not found", which reads as "nothing is installed".
fn harness_base_command(harness: &Harness) -> &'static str {
    match harness.kind {
        "dsh" => "dsh",
        "command-code" => "cmd",
        "claude-code" => "claude",
        "codex" => "codex",
        "opencode" => "opencode",
        "antigravity" => "agy",
        "pi" => "pi",
        _ => "",
    }
}

fn harnesses() -> Vec<Value> {
    HARNESSES
        .iter()
        .map(|harness| {
            let path = find_harness(harness);
            let available = path.is_some();
            let base = harness_base_command(harness);
            // Only meaningful when the ACP adapter itself was not found.
            let cli_path = if !available && base != harness.command {
                find_executable(base)
            } else {
                None
            };
            // An adapter that OR installs in place is reported even when the
            // plain CLI is absent: OR can download the whole package, so the
            // UI offers "Install ACP & Connect" for a clean machine too.
            let install = crate::acp_install::adapter_install_info(harness.kind);
            let installable = install.is_some();
            let missing_adapter = cli_path.is_some();
            let note = if missing_adapter {
                Some(format!(
                    "The {base} CLI is installed but the ACP adapter `{}` is missing; install it (for example `npm install -g {}`) to use {} in the Assistant.",
                    harness.command, harness.command, harness.label
                ))
            } else if installable && !available {
                Some(format!(
                    "{} is not installed on this host; install its ACP adapter `{}` in OR's own folder and connect.",
                    harness.label, harness.command
                ))
            } else {
                None
            };
            json!({
                "kind": harness.kind,
                "label": harness.label,
                "available": available,
                "path": path.map(|path| path.to_string_lossy().into_owned()),
                "adapter_command": harness.command,
                "base_command": base,
                "cli_path": cli_path.map(|path| path.to_string_lossy().into_owned()),
                "missing_adapter": missing_adapter,
                "acp_installable": installable,
                "acp_install": install,
                "note": note,
            })
        })
        .collect()
}

/// Says whether the requested harness is missing its ACP adapter over a plain
/// CLI that IS installed, so the refusal names the real gap.
fn missing_adapter_note(harness: &Harness) -> Option<String> {
    let base = harness_base_command(harness);
    if base.is_empty() || base == harness.command {
        return None;
    }
    let cli = find_executable(base)?;
    Some(format!(
        "The `{base}` CLI is installed at {}, but the ACP adapter `{}` is not. Install the adapter (for example `npm install -g {}`) and connect again.",
        cli.display(),
        harness.command,
        harness.command
    ))
}

/// Refuses to start an ACP harness inside the Flatpak sandbox.
///
/// The ACP harness is an external host program: it boots with the user's
/// provider credentials, relies on the host's Node/runtime toolchain and calls
/// the `or` CLI back over the host's local IPC descriptor. A Flatpak sandbox
/// has none of that (its /tmp is private and its home is ~/.var/app/<id>), so
/// starting a harness from inside it would report a started session that can
/// never edit the project. Pure so the decision can be tested without a
/// sandbox, matching ADR 0009's App Sandbox boundary for macOS.
fn harness_sandbox_refusal(flatpak_sandbox: bool) -> Option<FrameError> {
    flatpak_sandbox.then(|| {
        assistant_error(
            "ASSISTANT_SANDBOX_HOST_REQUIRED",
            "The Assistant cannot start an ACP harness inside the Flatpak sandbox: the harness needs the host's runtime, credentials and IPC bridge. Use the .deb build for the Assistant, or run the host harness there.",
        )
    })
}

fn find_requested_harness(
    wanted: Option<&str>,
    custom_path: &str,
) -> Result<HarnessInfo, FrameError> {
    if let Some(refusal) = harness_sandbox_refusal(or_platform::is_flatpak_sandbox()) {
        return Err(refusal);
    }
    let requested = wanted.filter(|value| !value.trim().is_empty());
    if requested == Some("custom") {
        let trimmed = custom_path.trim();
        if trimmed.is_empty() {
            return Err(assistant_error(
                "ASSISTANT_HARNESS_NOT_FOUND",
                "The custom ACP command path is empty.",
            ));
        }
        let direct = PathBuf::from(trimmed);
        let path = if direct.is_file() {
            Some(direct)
        } else {
            find_executable(trimmed)
        };
        let Some(path) = path else {
            return Err(assistant_error(
                "ASSISTANT_HARNESS_NOT_FOUND",
                &format!("The custom ACP command `{trimmed}` was not found on this host."),
            ));
        };
        return Ok(HarnessInfo {
            kind: "custom".to_owned(),
            label: "Custom ACP command".to_owned(),
            path,
        });
    }
    let mut candidates: Vec<&Harness> = Vec::new();
    if let Some(kind) = requested {
        if let Some(harness) = HARNESSES.iter().find(|harness| harness.kind == kind) {
            if harness_skipped_on_host(harness.kind) {
                return Err(assistant_error(
                    "ASSISTANT_HARNESS_NOT_FOUND",
                    "Command Code (`cmd`) is not a supported ACP harness on Windows: `cmd` is the Windows shell there.",
                ));
            }
            candidates.push(harness);
        } else {
            return Err(assistant_error(
                "ASSISTANT_HARNESS_UNKNOWN",
                &format!("The assistant harness `{kind}` is not supported."),
            ));
        }
    } else {
        candidates.extend(
            HARNESSES
                .iter()
                .filter(|harness| !harness_skipped_on_host(harness.kind)),
        );
    }
    let mut adapter_gaps: Vec<String> = Vec::new();
    for harness in candidates {
        if let Some(path) = find_harness(harness) {
            return Ok(HarnessInfo {
                kind: harness.kind.to_owned(),
                label: harness.label.to_owned(),
                path,
            });
        }
        if let Some(note) = missing_adapter_note(harness) {
            adapter_gaps.push(note);
        }
    }
    if !adapter_gaps.is_empty() {
        return Err(assistant_error(
            "ASSISTANT_HARNESS_ADAPTER_MISSING",
            &adapter_gaps.join(" "),
        ));
    }
    Err(assistant_error(
        "ASSISTANT_HARNESS_NOT_FOUND",
        "No ACP harness was found on this host. Install DeepSeek Harness, Claude Code, Codex, OpenCode, Antigravity or Pi.",
    ))
}

struct HarnessInfo {
    kind: String,
    label: String,
    path: PathBuf,
}

fn find_harness(harness: &Harness) -> Option<PathBuf> {
    if harness_skipped_on_host(harness.kind) {
        return None;
    }
    let override_name = match harness.kind {
        "dsh" => "OR_DSH_PATH",
        "claude-code" => "OR_CLAUDE_CODE_ACP_PATH",
        "codex" => "OR_CODEX_ACP_PATH",
        "opencode" => "OR_OPENCODE_PATH",
        "command-code" => "OR_COMMAND_CODE_ACP_PATH",
        "antigravity" => "OR_ANTIGRAVITY_PATH",
        "pi" => "OR_PI_ACP_PATH",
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
    // The CLI travels beside the application binary, named by the host adapter:
    // `or` on POSIX, `or.exe` on Windows. The bare `or` name never matched the
    // Windows package, so `ASSISTANT_OR_CLI_MISSING` refused every connect on an
    // installed Windows build.
    let cli_name = or_platform::host().helper_binary_name("or");
    let executable = env::current_exe().ok()?;
    for candidate in or_cli_candidates_for(&executable, &cli_name) {
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    find_executable("or")
}

/// Where the `or` CLI sits relative to the running application binary, in
/// search order: beside it (the packaged bundle layout) then the cargo target
/// directories of an ancestor (a development checkout). [cli_name] is the
/// host's executable name: `or` on POSIX, `or.exe` on Windows
/// (`or_platform::host().helper_binary_name("or")`).
fn or_cli_candidates_for(executable: &std::path::Path, cli_name: &str) -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(directory) = executable.parent() {
        candidates.push(directory.join(cli_name));
    }
    for ancestor in executable.ancestors().skip(1).take(10) {
        candidates.push(ancestor.join("target/release").join(cli_name));
        candidates.push(ancestor.join("target/debug").join(cli_name));
    }
    candidates
}

/// The install roots an ACP harness is commonly found in.
///
/// This is the same set the desktop's `assistant_settings.dart` searches, plus
/// the versioned Node roots a GUI-launched app cannot see: a Debian session
/// PATH is not the shell's, so `dsh` installed through nvm/pnpm is invisible
/// unless its directory is named here.
fn harness_directories() -> Vec<PathBuf> {
    let mut directories: Vec<PathBuf> = Vec::new();
    // An explicit search-root override (`OR_HARNESS_SEARCH_DIRS`, a PATH-like
    // list): let an isolated run (`or test`) name a clean, configured set of
    // directories the Assistant searches instead of the ambient host roots
    // (Homebrew's `/opt/homebrew/bin`, `~/.local/bin`, PATH). Same idea as
    // `PATH` for any tool, and never a test-mode flag: a production host that
    // sets it gets exactly those folders searched, no ambient fallback.
    if let Some(override_dirs) = env::var_os("OR_HARNESS_SEARCH_DIRS") {
        return env::split_paths(&override_dirs)
            .filter(|directory| !directory.as_os_str().is_empty())
            .collect();
    }
    // OR-managed ACP adapters first: an adapter OR installed in place must win
    // over a stale global copy so "Install ACP & Connect" is the harness the
    // Assistant actually launches.
    if let Some(bin) = crate::acp_install::adapters_bin_directory() {
        directories.push(bin);
    }
    // Windows publishes USERPROFILE, POSIX publishes HOME. A Windows launcher
    // sets neither `HOME` nor XDG; USERPROFILE is the home there.
    if let Some(home) = env::var_os("HOME").or_else(|| env::var_os("USERPROFILE")) {
        let home = PathBuf::from(home);
        for relative in [
            ".local/bin",
            ".dsh/bin",
            ".dsh/bin/runtime",
            ".bun/bin",
            ".cargo/bin",
            ".opencode/bin",
            ".pi/agent/bin",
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
    // Windows package-manager roots under the per-user folders: npm's global
    // `%APPDATA%\npm` shims, pnpm, Volta, the DSH installer and Node itself.
    // Built from the environment so they are inert on Linux/macOS.
    if let Some(app_data) = env::var_os("APPDATA") {
        let app_data = PathBuf::from(app_data);
        directories.push(app_data.join("npm"));
        directories.push(app_data.join("Volta").join("bin"));
        directories.push(app_data.join("dsh").join("bin"));
        directories.push(app_data.join("Python").join("Scripts"));
    }
    if let Some(local) = env::var_os("LOCALAPPDATA") {
        let local = PathBuf::from(local);
        directories.push(local.join("pnpm"));
        directories.push(local.join("Programs").join("dsh"));
        directories.push(local.join("Programs").join("DeepSeek Harness"));
        directories.push(local.join("Microsoft").join("WinGet").join("Links"));
        // The Antigravity CLI installer's default Windows target (`agy.exe`).
        directories.push(local.join("agy").join("bin"));
        // A per-user Node install (node.exe/npm.cmd here): npm `.cmd` shims in
        // `%APPDATA%\npm` run `node` from PATH, so a launcher window with the
        // minimal Windows PATH must still find it.
        directories.push(local.join("node"));
    }
    if let Some(files) = env::var_os("ProgramFiles") {
        let files = PathBuf::from(files);
        directories.push(files.join("nodejs"));
        directories.push(files.join("Git").join("cmd"));
    }
    directories.extend(or_platform::host().program_search_directories());
    for root in ["/opt/dsh/bin", "/opt/deepseek-harness/bin"] {
        directories.push(PathBuf::from(root));
    }
    directories
}

/// The preferred optional-tool folders (before `PATH`): the adapter's own
/// standard directories plus the per-user installer roots the adapter install
/// needs (`node`/`npm` in `~/.local/bin`, `~/.volta/bin`, the Windows npm/node
/// folders). Shared by the adapter installer and harness discovery.
pub(crate) fn preferred_program_directories() -> Vec<PathBuf> {
    let mut directories: Vec<PathBuf> = Vec::new();
    // OR-managed ACP adapters first.
    if let Some(bin) = crate::acp_install::adapters_bin_directory() {
        directories.push(bin);
    }
    if let Some(home) = env::var_os("HOME").or_else(|| env::var_os("USERPROFILE")) {
        let home = PathBuf::from(home);
        for relative in [
            ".local/bin",
            ".volta/bin",
            ".bun/bin",
            ".npm-global/bin",
            ".cargo/bin",
            ".nvm/versions/node",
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
    if let Some(app_data) = env::var_os("APPDATA") {
        let app_data = PathBuf::from(app_data);
        directories.push(app_data.join("npm"));
        directories.push(app_data.join("Volta").join("bin"));
    }
    if let Some(local) = env::var_os("LOCALAPPDATA") {
        let local = PathBuf::from(local);
        directories.push(local.join("pnpm"));
        directories.push(local.join("node"));
        directories.push(local.join("Microsoft").join("WinGet").join("Links"));
    }
    if let Some(files) = env::var_os("ProgramFiles") {
        directories.push(PathBuf::from(files).join("nodejs"));
    }
    directories.extend(or_platform::host().program_search_directories());
    directories
}

fn find_executable(name: &str) -> Option<PathBuf> {
    let mut directories = harness_directories();
    if env::var_os("OR_HARNESS_SEARCH_DIRS").is_none()
        && let Some(path) = env::var_os("PATH")
    {
        directories.extend(env::split_paths(&path));
    }
    // `or_platform::find_in_directories` tries the host's executable suffixes:
    // bare name on POSIX; `.exe`, `.cmd`, `.bat`, `.com` (and PATHEXT) on
    // Windows, so an npm shim `codex-acp.cmd` is found like `codex-acp`.
    or_platform::find_in_directories(&directories, name)
}

/// Windows `cmd` is the shell, not Command Code's ACP adapter. The desktop
/// skips `command-code` on Windows for the same reason.
fn harness_skipped_on_host(kind: &str) -> bool {
    kind == "command-code" && or_platform::host().identity().os == or_platform::OsFamily::Windows
}

/// The program and argument vector to spawn for a harness at `path`.
///
/// POSIX: the file itself plus its arguments. Windows: a `.cmd`/`.bat` shim
/// cannot be launched by `CreateProcess` directly, and going through
/// `cmd.exe /c` mangles `& ( ) %` in a user name and depends on the OEM code
/// page for Unicode paths. npm/pnpm installs write a small `.cmd` wrapper that
/// runs `node "%~dp0\node_modules\...\dist\index.js" %*`; the parser here reads
/// that wrapper and launches `node.exe <script>` directly. Anything that is not
/// a recognisable Node shim falls back to `cmd.exe /d /s /c` with UTF-8 code
/// page (`chcp 65001`) and quoted arguments.
fn harness_launch_command(path: &std::path::Path, arguments: &[String]) -> (PathBuf, Vec<String>) {
    let extension = path
        .extension()
        .map(|ext| ext.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if extension != "cmd" && extension != "bat" {
        return (path.to_path_buf(), arguments.to_vec());
    }
    if let Some((node, script)) = parse_node_cmd_shim(path) {
        let mut args = vec![script.to_string_lossy().into_owned()];
        args.extend(arguments.iter().cloned());
        return (node, args);
    }
    let mut command_line = String::from("chcp 65001>nul & call ");
    command_line.push_str(&cmd_quote(&path.to_string_lossy()));
    for argument in arguments {
        command_line.push(' ');
        command_line.push_str(&cmd_quote(argument));
    }
    (
        PathBuf::from("cmd.exe"),
        vec![
            "/d".to_owned(),
            "/s".to_owned(),
            "/c".to_owned(),
            command_line,
        ],
    )
}

/// Quotes one argument for `cmd.exe /c` (doubling embedded quotes for `call`).
fn cmd_quote(argument: &str) -> String {
    format!("\"{}\"", argument.replace('"', "\"\""))
}

/// Reads an npm/pnpm-style `.cmd` wrapper and returns `(node.exe, script.js)`
/// when it is the standard `node "%~dp0\node_modules\...\index.js" %*` shim.
///
/// Recognised shape (any spacing, CRLF or LF, optional `@ECHO off`, the
/// `IF EXIST "%~dp0\node.exe" (...)` block npm writes):
///   `"%~dp0\node.exe"  "%~dp0\node_modules\pkg\dist\index.js" %*`
/// The `%~dp0` prefix is resolved against the shim's own directory; quoted
/// paths and names with spaces, `&`, `(` or `)` and Unicode survive because
/// the values are passed as argv, never re-parsed by `cmd.exe`.
pub(crate) fn parse_node_cmd_shim(path: &std::path::Path) -> Option<(PathBuf, PathBuf)> {
    let text = std::fs::read_to_string(path).ok()?;
    let directory = path.parent()?;
    let resolve = |token: &str| -> Option<PathBuf> {
        let unquoted = token.trim().trim_matches('"').trim();
        if unquoted.is_empty() {
            return None;
        }
        // npm writes `"%~dp0\node.exe"` (the `%~dp0` prompt-expansion) and sets
        // `dp0=%~dp0` then writes `"%dp0%\node.exe"`. Both resolve to the shim's
        // own directory.
        let relative = unquoted
            .strip_prefix("%~dp0")
            .or_else(|| unquoted.strip_prefix("%dp0%"))
            .map(|rest| rest.trim_start_matches(['\\', '/']).replace('\\', "/"))
            .or_else(|| {
                let stripped = unquoted.strip_prefix("%dp0%")?;
                Some(stripped.trim_start_matches(['\\', '/']).replace('\\', "/"))
            });
        if let Some(relative) = relative {
            // Build with `Path::push` per component so the separator matches
            // this host (a literal "a/b" inside `join` stays mixed on Windows).
            let mut path = directory.to_path_buf();
            for part in relative.split('/').filter(|part| !part.is_empty()) {
                path.push(part);
            }
            return Some(path);
        }
        let path = PathBuf::from(unquoted);
        path.is_absolute().then_some(path)
    };
    // Every quoted or bare token on a line that is not a REM/:: comment.
    let mut node: Option<PathBuf> = None;
    let mut script: Option<PathBuf> = None;
    for line in text.lines() {
        let trimmed = line.trim().trim_start_matches('@').trim();
        let lower = trimmed.to_ascii_lowercase();
        if lower.starts_with("rem ") || lower.starts_with("::") {
            continue;
        }
        for token in cmd_tokens(trimmed) {
            let token_lower = token.to_ascii_lowercase();
            let ends = |suffix: &str| token_lower.ends_with(suffix);
            if ends("node.exe") && (token_lower.contains("%~dp0") || token_lower.contains("%dp0%"))
            {
                node = node.or_else(|| resolve(&token));
            } else if (ends(".js") || ends(".mjs") || ends(".cjs"))
                && (token_lower.contains("%~dp0") || token_lower.contains("%dp0%"))
            {
                script = script.or_else(|| resolve(&token));
            }
        }
    }
    let node = node?;
    let script = script?;
    if node.is_file() && script.is_file() {
        return Some((node, script));
    }
    None
}

/// Splits a `cmd` line into quoted (`"…"`) or whitespace-delimited tokens.
fn cmd_tokens(line: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut rest = line;
    loop {
        rest = rest.trim_start();
        if rest.is_empty() {
            break;
        }
        if let Some(after_quote) = rest.strip_prefix('"') {
            if let Some(end) = after_quote.find('"') {
                tokens.push(after_quote[..end].to_owned());
                rest = &after_quote[end + 1..];
                continue;
            }
            tokens.push(after_quote.to_owned());
            break;
        }
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        tokens.push(rest[..end].to_owned());
        rest = &rest[end..];
    }
    tokens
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
        .or_else(|| env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .filter(|home| home.is_dir())
        .or_else(|| env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from("/"))
}

/// The Flutter application-support folder shared by the installed agent
/// workspace and the app's non-secret preferences (the narration voice).
pub fn app_support_root() -> Option<PathBuf> {
    // One rule from the adapter: macOS = the bundle-id data root; Linux = the
    // CMake application id `io.github.huou07.or_app`; either honours
    // `OR_DATA_ROOT`. Dart's `HostPlatform.appSupportDirectory` follows the
    // same rule so the UI, the web surface and the assistant share one tree.
    or_platform::host().app_support_root()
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
This is a served-page session: its workspace project pointer is `project.web.json`,\n\
not `project.json`. A desktop window sharing this workspace owns `project.json`, so\n\
never write either pointer. Where the guides say `project.json`, use\n\
`project.web.json`; run `tools/or <verb> --attach project.web.json --json` from the\n\
workspace root.\n\n\
Read AGENTS.md in the session workspace when it is present and follow the one\n\
guide that matches the task. The or CLI (`tools/or`) is the project surface for\n\
every harness connected through ACP. Do not spawn sub-agents or send prompts or\n\
messages to other models. Use only the model selected for this session. The\n\
application owns the project and its history. Never edit the .orproj file or the\n\
project directory directly.\n\n\
Work in this order: read the project state (`or project summary --attach\n\
project.web.json --json`) and the timeline overview (`or timeline overview\n\
--attach project.web.json --json`) first; make the smallest edit the user asked\n\
for with an `or` verb; verify the change with a read; then save with `or project\n\
save --attach project.web.json` unless the user asked to review first. Times are\n\
exact NUM/DEN seconds or decimal seconds. Use only ids returned by a read. Never\n\
claim a change you did not make. If a command fails, report the error and the\n\
next concrete step. Keep replies short: say what changed, on which track, at\n\
what time.\n\n\
Add `--attach project.web.json --json` to every project verb. To discover\n\
commands run `or commands --json`; for one verb run `or timeline add-track\n\
--help`. Common editing commands:\n\
`or timeline add-track --kind video`\n\
`or media add --source /absolute/path`\n\
`or timeline insert-clip --track TRACK --media MEDIA --at 0/1 --source-start 0/1\n\
--duration 5/1`\n\
`or timeline set-clip-visual --clip CLIP --scale 1200`\n\
`or timeline add-keyframe --clip CLIP --channel opacity --at 0/1 --value 1`\n\
`or timeline set-text --track TRACK --clip CLIP --text Hello`\n\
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
    let (launcher_name, text) = or_platform::host().workspace_cli_launcher(or_cli);
    let launcher = tools.join(&launcher_name);
    let temporary = tools.join(format!(".{launcher_name}.{}.tmp", std::process::id()));
    std::fs::write(&temporary, text)
        .map_err(|error| format!("the or CLI launcher could not be written: {error}"))?;
    or_platform::host()
        .replace_file(&temporary, &launcher)
        .map_err(|error| format!("the or CLI launcher could not be saved: {error}"))?;
    or_platform::host()
        .set_executable(&launcher)
        .map_err(|error| format!("the or CLI launcher could not be marked executable: {error}"))?;
    Ok(())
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
    or_platform::host().write_private_file(path, bytes)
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
    or_platform::host().app_data_root()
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
    fn a_harness_that_advertises_a_full_access_mode_is_put_on_it() {
        // codex-acp advertises `mode` with a full-access preset while starting
        // sessions on the sandboxed `agent` preset; OR's policy is
        // danger-full-access, so connect selects the preset when it exists.
        let codex = vec![
            json!({"id": "model", "currentValue": "gpt-6-luna", "options": []}),
            json!({
                "id": "mode",
                "category": "mode",
                "currentValue": "agent",
                "options": [
                    {"value": "read-only"},
                    {"value": "workspace-write"},
                    {"value": "agent"},
                    {"value": "agent-full-access"}
                ]
            }),
        ];
        assert_eq!(full_access_mode_value(&codex), Some("agent-full-access"));
        // A session already on the full-access preset is left alone.
        let already = vec![json!({
            "id": "mode",
            "currentValue": "agent-full-access",
            "options": [{"value": "agent"}, {"value": "agent-full-access"}]
        })];
        assert_eq!(full_access_mode_value(&already), None);
        // A `mode` option with other meanings (opencode's build/plan) is never
        // rewritten.
        let opencode = vec![json!({
            "id": "mode",
            "currentValue": "build",
            "options": [{"value": "build"}, {"value": "plan"}]
        })];
        assert_eq!(full_access_mode_value(&opencode), None);
        // A harness with no `mode` option (claude-code) is unaffected.
        let claude = vec![json!({"id": "model", "currentValue": "default", "options": []})];
        assert_eq!(full_access_mode_value(&claude), None);
    }

    #[test]
    fn the_sandbox_refuses_to_start_a_host_harness_and_says_why() {
        assert!(harness_sandbox_refusal(false).is_none());
        let refusal = harness_sandbox_refusal(true).expect("a Flatpak sandbox refuses");
        assert_eq!(refusal.code, "ASSISTANT_SANDBOX_HOST_REQUIRED");
        assert!(
            refusal.message.contains("Flatpak sandbox"),
            "{}",
            refusal.message
        );
        assert!(refusal.message.contains(".deb"), "{}", refusal.message);
    }

    #[test]
    fn status_reports_whether_the_host_is_sandboxed() {
        let service = AssistantService::new();
        let status = service.status(None);
        assert_eq!(
            status["sandboxed"],
            or_platform::is_flatpak_sandbox(),
            "the status carries the same sandbox fact the refusal uses"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_cli_without_its_acp_adapter_is_reported_as_a_missing_adapter() {
        // A machine with the `codex` CLI but no `codex-acp` adapter: the status
        // names the gap and the connect refusal says which adapter is missing,
        // instead of reporting "no harness found" as if the CLI were absent.
        static ENV: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _lock = ENV.lock().unwrap_or_else(|poison| poison.into_inner());
        let scratch = std::env::temp_dir().join(format!(
            "or-harness-adapter-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let bin = scratch.join("home/.local/bin");
        std::fs::create_dir_all(&bin).unwrap();
        let cli = bin.join("codex");
        std::fs::write(&cli, "#!/bin/sh\nexit 0\n").unwrap();
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&cli, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        // Keep the host's own /opt/homebrew or ~/.local/bin out of the lookup
        // by pointing HOME at the scratch dir and PATH at the bare minimum.
        let saved_home = std::env::var_os("HOME");
        let saved_path = std::env::var_os("PATH");
        // SAFETY: serialised by ENV; restored below.
        unsafe {
            std::env::set_var("HOME", scratch.join("home"));
            std::env::set_var("PATH", "/usr/bin:/bin");
        }
        let rows = harnesses();
        let codex = rows
            .iter()
            .find(|row| row["kind"] == "codex")
            .expect("codex row");
        let available = codex["available"].as_bool().unwrap();
        let missing = codex["missing_adapter"].as_bool().unwrap_or(false);
        let cli_path = codex["cli_path"].as_str().map(str::to_owned);
        let note = codex["note"].as_str().map(str::to_owned);
        let refusal = find_requested_harness(Some("codex"), "");
        // SAFETY: serialised by ENV; restore the saved environment.
        unsafe {
            match saved_home {
                Some(v) => std::env::set_var("HOME", v),
                None => std::env::remove_var("HOME"),
            }
            match saved_path {
                Some(v) => std::env::set_var("PATH", v),
                None => std::env::remove_var("PATH"),
            }
        }
        let _ = std::fs::remove_dir_all(&scratch);
        // If the host itself carries a codex-acp somewhere on an OS root
        // (/opt/homebrew/bin is not reachable through HOME/PATH, but a
        // system-wide /usr/local/bin install would be) the adapter is found
        // and there is no gap to report.
        if available {
            assert!(refusal.is_ok(), "a system-wide codex-acp was found");
            return;
        }
        assert!(
            missing,
            "missing_adapter must be true when the CLI is present: {codex}"
        );
        assert!(
            cli_path
                .as_deref()
                .is_some_and(|path| path.ends_with("/.local/bin/codex")),
            "cli_path should name the installed CLI: {codex}"
        );
        assert!(
            note.as_deref()
                .is_some_and(|text| text.contains("codex-acp")),
            "the note should name the missing adapter: {codex}"
        );
        let error = match refusal {
            Ok(_) => panic!("a system-wide codex-acp was found; the gap cannot be tested here"),
            Err(error) => error,
        };
        assert_eq!(error.code, "ASSISTANT_HARNESS_ADAPTER_MISSING");
        assert!(error.message.contains("codex-acp"), "{}", error.message);
        assert!(error.message.contains("codex"), "{}", error.message);
    }

    #[test]
    fn harnesses_list_antigravity_and_pi_without_acp_suffixes() {
        let kinds: Vec<&str> = HARNESSES.iter().map(|harness| harness.kind).collect();
        assert_eq!(
            kinds,
            [
                "dsh",
                "command-code",
                "claude-code",
                "codex",
                "opencode",
                "antigravity",
                "pi",
            ]
        );
        for harness in HARNESSES {
            assert!(
                !harness.label.contains("(ACP)"),
                "label still carries the redundant suffix: {}",
                harness.label
            );
        }
        let antigravity = HARNESSES
            .iter()
            .find(|harness| harness.kind == "antigravity")
            .unwrap();
        assert_eq!(antigravity.label, "Antigravity");
        assert_eq!(antigravity.command, "agy");
        assert_eq!(antigravity.arguments, ["acp"]);
        let pi = HARNESSES
            .iter()
            .find(|harness| harness.kind == "pi")
            .unwrap();
        assert_eq!(pi.label, "Pi");
        assert_eq!(pi.command, "pi-acp");
        assert!(pi.arguments.is_empty());
    }

    #[test]
    fn model_selection_reads_array_and_provider_model_identifiers() {
        assert_eq!(
            model_selection("[\"deepseek\",\"deepseek-v4.1-flash\"]"),
            Some(("deepseek".to_owned(), "deepseek-v4.1-flash".to_owned()))
        );
        assert_eq!(
            model_selection("commandcode/deepseek/deepseek-v4.1-flash"),
            Some((
                "commandcode".to_owned(),
                "deepseek/deepseek-v4.1-flash".to_owned()
            ))
        );
        assert_eq!(model_selection("plain-model"), None);
    }

    #[test]
    fn session_config_normalises_new_acp_models_object() {
        let created = json!({
            "sessionId": "s",
            "models": {
                "currentModelId": "opus",
                "availableModels": [
                    {"modelId": "default", "name": "Default (recommended)"},
                    {"modelId": "opus", "name": "Opus", "description": "Most capable"}
                ]
            }
        });
        let (options, uses_model_method) = session_config_from_created(&created);
        assert!(uses_model_method);
        let model = options
            .iter()
            .find(|option| option["id"] == "model")
            .unwrap();
        assert_eq!(model["currentValue"], "opus");
        assert_eq!(model["options"][1]["value"], "opus");
        assert_eq!(model["options"][1]["name"], "Opus");
        let updated = update_model_option(&options, "default");
        assert_eq!(
            updated
                .iter()
                .find(|option| option["id"] == "model")
                .unwrap()["currentValue"],
            "default"
        );

        let existing = json!({
            "configOptions": [{
                "id": "model",
                "currentValue": "commandcode/deepseek/deepseek-v4.1-flash",
                "options": [{"value": "commandcode/deepseek/deepseek-v4.1-flash"}]
            }]
        });
        let (options, uses_model_method) = session_config_from_created(&existing);
        assert!(!uses_model_method);
        assert_eq!(options.len(), 1);
    }

    #[test]
    fn sync_session_config_reads_pi_thought_level_and_model() {
        let mut session = AgentSession::new("s".to_owned(), "Session 1".to_owned());
        session.config_options = serde_json::from_value(json!([
            {
                "id": "model",
                "category": "model",
                "currentValue": "commandcode/meta/muse-ember-1.1",
                "options": [{
                    "value": "commandcode/meta/muse-ember-1.1",
                    "name": "commandcode/Muse Ember 1.1"
                }]
            },
            {
                "id": "thought_level",
                "category": "thought_level",
                "currentValue": "medium",
                "options": [
                    {"value": "off", "name": "Thinking: off"},
                    {"value": "medium", "name": "Thinking: medium"}
                ]
            }
        ]))
        .unwrap();
        sync_session_config(&mut session);
        assert_eq!(session.provider.as_deref(), Some("commandcode"));
        assert_eq!(session.model.as_deref(), Some("meta/muse-ember-1.1"));
        assert_eq!(
            session.model_name.as_deref(),
            Some("commandcode/Muse Ember 1.1")
        );
        assert_eq!(session.reasoning.as_deref(), Some("medium"));
        assert_eq!(session.reasoning_name.as_deref(), Some("Thinking: medium"));
    }

    #[test]
    fn the_host_answers_permission_requests_for_every_harness() {
        // The same OR-level policy applies to any ACP harness: the first allow
        // option is selected, whatever the harness kind is.
        let full_access: bool = ASSISTANT_FULL_ACCESS;
        assert!(full_access);
        let request = json!({
            "sessionId": "s",
            "options": [
                {"optionId": "deny-1", "kind": "reject_once", "name": "Deny"},
                {"optionId": "allow-1", "kind": "allow_once", "name": "Allow"},
                {"optionId": "allow-2", "kind": "allow_always", "name": "Allow always"},
            ]
        });
        assert_eq!(
            allow_option_for_permission(&request).as_deref(),
            Some("allow-1")
        );
        // A request without any allow option is not auto-answered.
        let deny_only = json!({"options": [{"optionId": "d", "kind": "reject_once"}]});
        assert_eq!(allow_option_for_permission(&deny_only), None);
    }
}

static SHARED_ASSISTANT: OnceLock<Arc<AssistantService>> = OnceLock::new();

/// The one assistant service for this process, shared by the desktop window
/// and the embedded Web Remote server.
pub fn shared_assistant_service() -> Arc<AssistantService> {
    let service = SHARED_ASSISTANT
        .get_or_init(|| Arc::new(AssistantService::new()))
        .clone();
    install_terminate_teardown(Arc::clone(&service));
    service
}

/// Installs the one-time SIGTERM teardown for the shared assistant service.
///
/// When the app is terminated by a signal (the headless web host under a
/// service manager, or a plain `kill`), the process exits without running any
/// `Drop` impl, so an ACP harness spawned for the assistant would survive as an
/// orphan. The host adapter's terminate hook runs this callback on a watcher
/// thread before the process exits: it disconnects the assistant, which ends
/// the harness process group. Installed once per process.
fn install_terminate_teardown(service: Arc<AssistantService>) {
    static INSTALLED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if INSTALLED.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    or_platform::host().install_terminate_hook(Box::new(move || {
        let _ = service.disconnect();
    }));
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
        assert_eq!(
            kinds,
            ["assistant", "thought", "tool", "tool_result", "user"]
        );
        let message = history[0]["text"].as_str().unwrap();
        assert!(message.starts_with("t0 ") && message.ends_with("t499 "));
    }

    #[test]
    fn stderr_error_line_reads_the_quoted_message_not_the_closing_brace() {
        let stderr = "Error handling request {\n  id: 22,\n  message: 'Authentication required: Configure an API key.',\n  data: {}\n}";
        assert_eq!(
            stderr_error_line(stderr),
            "Authentication required: Configure an API key."
        );
        assert_eq!(stderr_error_line("plain failure\n}"), "plain failure");
    }

    #[test]
    fn chunks_without_message_id_fold_into_one_history_message() {
        let mut log = EventLog::default();
        for text in [
            "Hi",
            "! I",
            "'m here",
            " with you.",
            "\n\nSecond paragraph.",
        ] {
            log.push(json!({
                "kind": "update",
                "update": {
                    "sessionUpdate": "agent_message_chunk",
                    "content": {"text": text, "type": "text"},
                },
            }));
        }
        let history = log.history_after(0);
        assert_eq!(history.len(), 1, "one streamed answer is one history row");
        assert_eq!(
            history[0]["text"].as_str().unwrap(),
            "Hi! I'm here with you.\n\nSecond paragraph."
        );
    }

    #[test]
    fn transcript_survives_a_restart_with_thought_tool_and_run_id() {
        let mut log = EventLog::default();
        log.push(json!({"kind": "user", "text": "make a cut", "run_id": 1}));
        log.push(json!({
            "kind": "update",
            "run_id": 1,
            "update": {
                "sessionUpdate": "agent_thought_chunk",
                "messageId": "t-1",
                "content": {"text": "planning"},
            },
        }));
        log.push(json!({
            "kind": "update",
            "run_id": 1,
            "update": {"sessionUpdate": "tool_call", "toolCallId": "c-1", "title": "or"},
        }));
        log.push(json!({
            "kind": "update",
            "run_id": 1,
            "update": {"sessionUpdate": "tool_call_update", "toolCallId": "c-1", "status": "completed"},
        }));
        log.push(json!({
            "kind": "update",
            "run_id": 1,
            "update": {"sessionUpdate": "tool_call_update", "toolCallId": "c-2", "status": "completed"},
        }));
        let mut transcripts = HashMap::new();
        transcripts.insert("session-1".to_owned(), log.history_after(0));
        let dir = std::env::temp_dir().join(format!(
            "or-transcript-{}-{}",
            std::process::id(),
            now_millis()
        ));
        let path = dir.join("transcripts.v1.json");
        save_transcripts_to(&path, &transcripts);
        let loaded = load_transcripts_from(&path);
        let rows = loaded.get("session-1").expect("transcript restored");
        let kinds: Vec<_> = rows
            .iter()
            .map(|entry| entry["kind"].as_str().unwrap().to_owned())
            .collect();
        assert_eq!(kinds, ["user", "thought", "tool", "tool_result"]);
        assert_eq!(rows[0]["run_id"], 1);
        assert_eq!(rows[0]["seq"], rows[0]["sequence"]);
        assert!(rows[1]["text"].as_str().unwrap().contains("planning"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn stale_updates_are_dropped_after_cancel() {
        let core = Arc::new(Mutex::new(Core::default()));
        {
            let mut guard = core.lock().unwrap();
            let mut session = AgentSession::new("session-1".to_owned(), "Session 1".to_owned());
            session.accept_updates = false;
            guard.sessions.push(session);
            guard.set_active(Some("session-1".to_owned()));
        }
        handle_line(
            &core,
            &json!({
                "method": "session/update",
                "params": {
                    "sessionId": "session-1",
                    "update": {
                        "sessionUpdate": "agent_message_chunk",
                        "content": {"text": "late chunk"},
                    },
                },
            })
            .to_string(),
        );
        let guard = core.lock().unwrap();
        let session = guard.session(Some("session-1")).unwrap();
        assert!(session.events.events.is_empty());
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
    fn harness_patch_carries_the_shared_no_subagent_instruction() {
        let dir = env::temp_dir().join(format!("or-web-patch-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = write_harness_patch(None, &dir, None).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        // The no-delegation rule is shared guidance, not a harness-specific
        // plugin toggle: the persona says it plainly.
        assert!(text.contains("Do not spawn sub-agents"));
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

#[cfg(test)]
mod session_usage_tests {
    use super::*;

    #[test]
    fn config_sync_reports_exact_model_and_reasoning_names() {
        let mut session = AgentSession::new("s1".to_owned(), "Session 1".to_owned());
        session.config_options = json!([
            {
                "id": "model",
                "currentValue": "[\"deepseek\",\"deepseek-v4.1-pro\"]",
                "options": [{
                    "group": "deepseek",
                    "name": "DeepSeek",
                    "options": [
                        {"value": "[\"deepseek\",\"deepseek-v4.1-flash\"]", "name": "DeepSeek V4.1 Flash"},
                        {"value": "[\"deepseek\",\"deepseek-v4.1-pro\"]", "name": "DeepSeek V4.1 Pro"}
                    ]
                }]
            },
            {
                "id": "reasoning_effort",
                "currentValue": "high",
                "options": [
                    {"value": "low", "name": "Low"},
                    {"value": "high", "name": "High"}
                ]
            }
        ])
        .as_array()
        .cloned()
        .unwrap();
        sync_session_config(&mut session);

        assert_eq!(session.provider.as_deref(), Some("deepseek"));
        assert_eq!(session.model.as_deref(), Some("deepseek-v4.1-pro"));
        assert_eq!(session.model_name.as_deref(), Some("DeepSeek V4.1 Pro"));
        assert_eq!(session.reasoning.as_deref(), Some("high"));
        assert_eq!(session.reasoning_name.as_deref(), Some("High"));

        let summary = session.summary(true, true);
        assert_eq!(summary["model_name"], "DeepSeek V4.1 Pro");
        assert_eq!(summary["reasoning"], "high");
        assert_eq!(summary["reasoning_name"], "High");
    }

    #[test]
    fn reported_usage_accumulates_cumulative_and_per_turn_reports() {
        let mut session = AgentSession::new("s1".to_owned(), "Session 1".to_owned());
        apply_reported_usage(
            &mut session,
            &json!({
                "inputTokens": 100,
                "outputTokens": 20,
                "totalTokens": 120,
                "thoughtTokens": 10,
                "cachedReadTokens": 5
            }),
            1,
        );
        let first = session.usage.as_ref().unwrap();
        assert_eq!(first["inputTokens"], 100);
        assert_eq!(first["outputTokens"], 20);
        assert_eq!(first["totalTokens"], 120);
        assert_eq!(session.usage_turns.len(), 1);
        assert_eq!(session.usage_turns[0]["totalTokens"], 120);

        apply_reported_usage(
            &mut session,
            &json!({
                "inputTokens": 160,
                "outputTokens": 40,
                "totalTokens": 200,
                "thoughtTokens": 15,
                "cachedReadTokens": 8
            }),
            2,
        );
        let second = session.usage.as_ref().unwrap();
        assert_eq!(second["inputTokens"], 160);
        assert_eq!(second["totalTokens"], 200);
        assert_eq!(session.usage_turns.len(), 2);
        assert_eq!(session.usage_turns[1]["inputTokens"], 60);
        assert_eq!(session.usage_turns[1]["outputTokens"], 20);
        assert_eq!(session.usage_turns[1]["totalTokens"], 80);
        assert_eq!(session.usage_turns[1]["thoughtTokens"], 5);
        assert_eq!(session.usage_turns[1]["cachedReadTokens"], 3);

        // A repeated cumulative snapshot adds no phantom turn.
        apply_reported_usage(
            &mut session,
            &json!({
                "inputTokens": 160,
                "outputTokens": 40,
                "totalTokens": 200,
                "thoughtTokens": 15,
                "cachedReadTokens": 8
            }),
            3,
        );
        assert_eq!(session.usage_turns.len(), 2);

        // A smaller per-turn report is accumulated, not mistaken for a reset.
        apply_reported_usage(
            &mut session,
            &json!({"inputTokens": 10, "outputTokens": 5, "totalTokens": 15}),
            4,
        );
        let third = session.usage.as_ref().unwrap();
        assert_eq!(third["inputTokens"], 170);
        assert_eq!(third["outputTokens"], 45);
        assert_eq!(third["totalTokens"], 215);
        assert_eq!(session.usage_turns.len(), 3);
        assert_eq!(session.usage_turns[2]["totalTokens"], 15);
    }

    #[test]
    fn summary_preserves_usage_and_context_for_the_session_store() {
        let mut session = AgentSession::new("s1".to_owned(), "Session 1".to_owned());
        session.model = Some("deepseek-v4.1-flash".to_owned());
        session.model_name = Some("DeepSeek V4.1 Flash".to_owned());
        session.reasoning = Some("high".to_owned());
        session.reasoning_name = Some("High".to_owned());
        session.context_used = Some(4096);
        session.context_size = Some(128000);
        apply_reported_usage(
            &mut session,
            &json!({"inputTokens": 100, "outputTokens": 20, "totalTokens": 120}),
            1,
        );
        let summary = session.summary(false, true);
        assert_eq!(summary["usage"]["inputTokens"], 100);
        assert_eq!(summary["usage"]["outputTokens"], 20);
        assert_eq!(summary["usage"]["totalTokens"], 120);
        assert_eq!(summary["usage_turns"][0]["totalTokens"], 120);
        assert_eq!(summary["context_used"], 4096);
        assert_eq!(summary["context_size"], 128000);
        assert_eq!(summary["reasoning_name"], "High");
    }
    #[test]
    fn host_preferences_round_trip_and_keep_old_workspace_files() {
        let old = r#"{"mode":"custom","path":"/tmp/project"}"#;
        let parsed = parse_workspace_prefs(old);
        assert_eq!(parsed.mode, "custom");
        assert_eq!(parsed.path, "/tmp/project");
        assert_eq!(parsed.harness_kind, "");
        assert_eq!(parsed.harness_path, "");

        let full = r#"{"mode":"project","path":"","harness_kind":"opencode","harness_path":"/opt/opencode"}"#;
        assert_eq!(
            parse_workspace_prefs(full),
            HostWorkspacePrefs {
                mode: "project".to_owned(),
                path: String::new(),
                harness_kind: "opencode".to_owned(),
                harness_path: "/opt/opencode".to_owned(),
            }
        );
        // Unknown harness names are preserved on disk but display as auto; the
        // loader never rewrites the file just because a build does not know it.
        assert_eq!(stored_harness_kind("future-harness"), "");
        assert_eq!(
            parse_workspace_prefs(r#"{"harness_kind":"future-harness"}"#).harness_kind,
            ""
        );
    }

    #[test]
    fn harness_preferences_accept_wire_and_enum_spellings() {
        assert_eq!(normalize_harness_kind("auto").unwrap(), "");
        assert_eq!(normalize_harness_kind("").unwrap(), "");
        assert_eq!(normalize_harness_kind("dsh").unwrap(), "dsh");
        assert_eq!(
            normalize_harness_kind("commandCode").unwrap(),
            "command-code"
        );
        assert_eq!(
            normalize_harness_kind("claude-code").unwrap(),
            "claude-code"
        );
        assert_eq!(normalize_harness_kind("pi").unwrap(), "pi");
        assert_eq!(normalize_harness_kind("custom").unwrap(), "custom");
        assert!(normalize_harness_kind("not-a-harness").is_err());
    }

    #[test]
    fn status_reports_the_stored_harness_preference() {
        let core = Core {
            preferred_harness: "opencode".to_owned(),
            preferred_harness_path: "/opt/opencode".to_owned(),
            ..Default::default()
        };
        let service = AssistantService {
            core: Arc::new(Mutex::new(core)),
            next_id: AtomicI64::new(1),
        };
        let status = service.status(None);
        assert_eq!(status["preferred_harness"], "opencode");
        assert_eq!(status["preferred_harness_path"], "/opt/opencode");
    }

    #[test]
    fn an_npm_cmd_shim_is_parsed_to_launch_node_directly_with_a_hostile_user_path() {
        // A user folder with a space, `&`, parentheses and Vietnamese
        // diacritics: the npm shim writes `"%~dp0\node.exe" "%~dp0\node_modules\...\index.js" %*`.
        let scratch = or_scratch::Scratch::new("web-assistant-cmd-shim");
        let dir = scratch.path().join("Nguyễn Văn A & (test)").join("npm");
        std::fs::create_dir_all(dir.join("node_modules").join("codex-acp").join("dist")).unwrap();
        std::fs::create_dir_all(dir.join("node_modules").join(".bin")).unwrap();
        let node = dir.join("node.exe");
        std::fs::write(&node, b"").unwrap();
        let script = dir
            .join("node_modules")
            .join("codex-acp")
            .join("dist")
            .join("index.js");
        std::fs::write(&script, b"// entry").unwrap();
        let shim = dir.join("codex-acp.cmd");
        std::fs::write(
            &shim,
            "@ECHO off\r\nGOTO start\r\n:find_dp0\r\nSET dp0=%~dp0\r\nEXIT /b\r\n:start\r\nSETLOCAL\r\nCALL :find_dp0\r\n\r\nIF EXIST \"%dp0%\\node.exe\" (\r\n  SET \"_prog=%dp0%\\node.exe\"\r\n) ELSE (\r\n  SET \"_prog=node\"\r\n)\r\nendLocal & goto #_undefined_# 2>NUL || title %COMSPEC% & \"%_prog%\"  \"%dp0%\\node_modules\\codex-acp\\dist\\index.js\" %*\r\n",
        )
        .unwrap();
        let (program, args) =
            harness_launch_command(&shim, &["--acp".to_owned(), "a b & (c)".to_owned()]);
        assert_eq!(
            program, node,
            "the shim must resolve to the adjacent node.exe"
        );
        assert_eq!(args[0], script.to_string_lossy());
        assert_eq!(args[1..], ["--acp".to_owned(), "a b & (c)".to_owned()]);
    }

    #[test]
    fn a_non_node_cmd_wrapper_falls_back_to_cmd_exe_with_utf8_and_quoting() {
        let scratch = or_scratch::Scratch::new("web-assistant-cmd-other");
        let shim = scratch.path().join("my harness & (x).cmd");
        std::fs::write(&shim, "@echo off\r\necho %*\r\n").unwrap();
        let (program, args) =
            harness_launch_command(&shim, &["--patch".to_owned(), "x".to_owned()]);
        assert_eq!(program.to_string_lossy().to_ascii_lowercase(), "cmd.exe");
        assert_eq!(args[0..3], ["/d", "/s", "/c"]);
        assert!(args[3].contains("chcp 65001"), "{}", args[3]);
        assert!(args[3].contains("call"), "{}", args[3]);
        assert!(args[3].contains("my harness & (x).cmd"), "{}", args[3]);
    }

    #[test]
    fn command_code_is_skipped_on_windows_only() {
        // The helper reads the installed host adapter; under the portable
        // fallback (a Linux/macOS test binary without an adapter install)
        // identity().os is the compile-time OS rather than the simulated one.
        if or_platform::host().identity().os == or_platform::OsFamily::Linux {
            assert!(!harness_skipped_on_host("command-code"));
        }
        // The branch itself is pure over the identity; a Windows identity skips.
        assert_eq!(harness_skipped_on_host("codex"), false);
    }
}

#[cfg(test)]
mod or_cli_candidates_tests {
    use super::or_cli_candidates_for;
    use std::path::Path;

    #[test]
    fn the_cli_candidates_name_the_host_binary_beside_the_application() {
        // The packaged Windows bundle ships `or.exe` beside `or_app.exe`, the
        // POSIX bundles ship `or`; the candidate list must carry the adapter's
        // name, not a bare `or` that never matches on Windows.
        let candidates = or_cli_candidates_for(Path::new("/opt/opencut-reinforced/or_app"), "or");
        assert_eq!(candidates[0], Path::new("/opt/opencut-reinforced/or"));
        // A host whose CLI is named `or.exe` (Windows) must find the suffixed
        // sibling, never the bare `or` name.
        let exe_dir = std::env::temp_dir().join("or-cli-candidate-test");
        let windows = or_cli_candidates_for(&exe_dir.join("or_app.exe"), "or.exe");
        assert_eq!(
            windows[0].file_name().and_then(|name| name.to_str()),
            Some("or.exe"),
            "{windows:?}"
        );
        assert_eq!(windows[0].parent(), Some(exe_dir.as_path()));
    }

    #[test]
    fn the_candidate_list_falls_back_to_the_cargo_target_directories() {
        let candidates =
            or_cli_candidates_for(Path::new("/repo/apps/or_app/build/x64/or_app"), "or");
        assert!(
            candidates.iter().any(|c| c.ends_with("target/release/or")),
            "{candidates:?}"
        );
        assert!(
            candidates.iter().any(|c| c.ends_with("target/debug/or")),
            "{candidates:?}"
        );
    }
}

#[cfg(test)]
mod harness_search_override_tests {
    use super::*;

    /// `OR_HARNESS_SEARCH_DIRS` replaces the ambient harness search roots with a
    /// clean, explicit set — the mechanism `or test` uses so a host with every
    /// adapter installed still reports a sandbox-built CLI shim as
    /// `missing_adapter`, without hiding or renaming any host file.
    #[test]
    fn the_search_dir_override_replaces_ambient_roots() {
        let saved = env::var_os("OR_HARNESS_SEARCH_DIRS");
        // `env::join_paths` uses the host's separator (`:` POSIX, `;` Windows),
        // the same rule the override reader applies.
        let override_dirs = env::join_paths(["or-search-a", "or-search-b"])
            .expect("the test folders are valid path entries");
        // SAFETY: this test binary's other readers of the variable are in this
        // module and run serialized by the test harness on this single-threaded
        // case; the previous value is restored below.
        unsafe {
            env::set_var("OR_HARNESS_SEARCH_DIRS", &override_dirs);
        }
        let directories = harness_directories();
        assert_eq!(
            directories,
            vec![PathBuf::from("or-search-a"), PathBuf::from("or-search-b")],
            "the override must be the whole search set (no ambient Homebrew/home roots)"
        );
        // SAFETY: restored value held from the start of the test.
        unsafe {
            match saved {
                Some(value) => env::set_var("OR_HARNESS_SEARCH_DIRS", value),
                None => env::remove_var("OR_HARNESS_SEARCH_DIRS"),
            }
        }
    }
}
