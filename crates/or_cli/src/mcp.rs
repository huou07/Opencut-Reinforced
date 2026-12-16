//! A local MCP (Model Context Protocol) server that lets an external agent
//! drive the running Opencut Reinforced project.
//!
//! The server owns no project state. Every tool call attaches to the live
//! application over the same local IPC descriptor the `or --attach` verbs use,
//! so an agent is another client of the validated command and query path. The
//! only privileged step is motion materialisation, which the application
//! runtime performs because it owns the FFmpeg encoder.

use serde_json::{Value, json};
use std::{
    ffi::OsString,
    io::{BufRead, Write},
    path::PathBuf,
    process::Command,
};

const SERVER_NAME: &str = "opencut-reinforced";
const PROTOCOL_VERSIONS: [&str; 3] = ["2024-11-05", "2025-03-26", "2025-06-18"];
const DEFAULT_PROTOCOL_VERSION: &str = "2025-06-18";
const MAX_PAGE: u32 = 100;

/// Runs the MCP stdio loop until stdin closes.
pub(super) fn run(args: &[OsString]) -> Result<(), String> {
    let mut descriptor: Option<PathBuf> = None;
    let mut pointer: Option<PathBuf> = None;
    let mut index = 0;
    while index < args.len() {
        let flag = args[index]
            .to_str()
            .ok_or_else(|| "mcp option name must be valid UTF-8".to_owned())?;
        match flag {
            "--descriptor" => {
                index += 1;
                let value = args
                    .get(index)
                    .ok_or_else(|| "--descriptor requires a path".to_owned())?;
                descriptor = Some(PathBuf::from(value));
            }
            "--pointer" => {
                index += 1;
                let value = args
                    .get(index)
                    .ok_or_else(|| "--pointer requires a path".to_owned())?;
                pointer = Some(PathBuf::from(value));
            }
            "-h" | "--help" => {
                // Asked for help, so answer with help: exit 0 and stdout, which is
                // what every other verb does. `Err(usage())` answered on stderr with
                // exit 2 -- the shape of a REFUSAL -- so `or mcp --help` read as a
                // failure to every caller that checks an exit code, and it was the
                // one documented verb in the block that did. Measured 2026-12-08 by
                // asking each of the 137 documented verbs for its own help.
                self::print_help()?;
                return Ok(());
            }
            other => return Err(format!("unknown option: {other}\n\n{}", usage())),
        }
        index += 1;
    }
    if descriptor.is_none() && pointer.is_none() {
        return Err(format!(
            "one of --descriptor or --pointer is required\n\n{}",
            usage()
        ));
    }

    let server = Server {
        descriptor,
        pointer,
    };
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    for line in stdin.lock().lines() {
        let line = line.map_err(|error| format!("could not read a request: {error}"))?;
        if line.trim().is_empty() {
            continue;
        }
        let message: Value = match serde_json::from_str(&line) {
            Ok(message) => message,
            Err(error) => {
                let response = json!({
                    "jsonrpc": "2.0",
                    "id": Value::Null,
                    "error": {"code": -32700, "message": format!("parse error: {error}")},
                });
                write_message(&mut stdout, &response)?;
                continue;
            }
        };
        if let Some(response) = server.handle(&message) {
            write_message(&mut stdout, &response)?;
        }
    }
    Ok(())
}

/// Prints the MCP block on stdout, the way every other verb answers `--help`.
fn print_help() -> Result<(), String> {
    use std::io::Write;
    let mut stdout = std::io::stdout();
    writeln!(stdout, "{}", usage()).map_err(|error| format!("could not write help: {error}"))
}

fn usage() -> String {
    "Usage:\n  or mcp --descriptor PATH\n  or mcp --pointer PATH\n\nServes Model Context Protocol tools over stdio for the live project behind the local IPC descriptor. --pointer names a small JSON file the application rewrites when the open project changes; it is re-read on every tool call.".to_owned()
}

fn write_message(stdout: &mut impl Write, message: &Value) -> Result<(), String> {
    let encoded =
        serde_json::to_string(message).map_err(|error| format!("could not encode: {error}"))?;
    stdout
        .write_all(encoded.as_bytes())
        .and_then(|()| stdout.write_all(b"\n"))
        .and_then(|()| stdout.flush())
        .map_err(|error| format!("could not write a response: {error}"))
}

struct Server {
    descriptor: Option<PathBuf>,
    pointer: Option<PathBuf>,
}

impl Server {
    fn handle(&self, message: &Value) -> Option<Value> {
        let id = message.get("id").cloned();
        let method = message.get("method").and_then(Value::as_str);
        // A notification carries no id and never receives a response.
        let id = id.filter(|value| !value.is_null())?;
        let Some(method) = method else {
            return Some(json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": {"code": -32600, "message": "invalid request"},
            }));
        };
        match method {
            "initialize" => {
                let requested = message
                    .get("params")
                    .and_then(|params| params.get("protocolVersion"))
                    .and_then(Value::as_str)
                    .unwrap_or(DEFAULT_PROTOCOL_VERSION);
                let version = if PROTOCOL_VERSIONS.contains(&requested) {
                    requested
                } else {
                    DEFAULT_PROTOCOL_VERSION
                };
                Some(json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": {
                        "protocolVersion": version,
                        "capabilities": {"tools": {}},
                        "serverInfo": {
                            "name": SERVER_NAME,
                            "version": env!("CARGO_PKG_VERSION"),
                        },
                    },
                }))
            }
            "ping" => Some(json!({"jsonrpc": "2.0", "id": id, "result": {}})),
            "tools/list" => Some(json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {"tools": tool_definitions()},
            })),
            "tools/call" => {
                let params = message.get("params").cloned().unwrap_or(Value::Null);
                let name = params
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned();
                let arguments = params
                    .get("arguments")
                    .cloned()
                    .filter(|value| value.is_object())
                    .unwrap_or_else(|| json!({}));
                let result = self.call_tool(&name, &arguments);
                Some(match result {
                    Ok(text) => json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {"content": [{"type": "text", "text": text}], "isError": false},
                    }),
                    Err(message) => json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {"content": [{"type": "text", "text": message}], "isError": true},
                    }),
                })
            }
            other => Some(json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": {"code": -32601, "message": format!("unknown method: {other}")},
            })),
        }
    }

    fn call_tool(&self, name: &str, arguments: &Value) -> Result<String, String> {
        match name {
            "project_status" => self.project_status(),
            "timeline_overview" => self.timeline_overview(),
            "run_cli" => self.run_cli(arguments),
            other => Err(format!(
                "unknown tool: {other}. The OR MCP surface is the CLI plus three readers; \
                 run `or --help` or call run_cli to reach any verb."
            )),
        }
    }

    fn project_status(&self) -> Result<String, String> {
        let summary = self.run_or(&["project", "summary"])?;
        let description = self.run_or(&["session", "describe"])?;
        let mut value = summary;
        if let Some(object) = value.as_object_mut() {
            if let Some(dirty) = description.get("dirty") {
                object.insert("dirty".to_owned(), dirty.clone());
            }
            if let Some(pointer) = self.pointer_state()
                && let Some(project_path) = pointer.get("project_path").and_then(Value::as_str)
            {
                object.insert(
                    "project_path".to_owned(),
                    Value::String(project_path.to_owned()),
                );
            }
        }
        pretty(value)
    }

    fn timeline_overview(&self) -> Result<String, String> {
        let tracks = self.run_or(&["timeline", "tracks"])?;
        let track_items = tracks
            .get("timeline_tracks_v2")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let mut combined = Vec::with_capacity(track_items.len());
        for track in &track_items {
            let track_id = track
                .get("track_id")
                .and_then(Value::as_str)
                .ok_or_else(|| "the tracks query returned a track without an id".to_owned())?;
            let clips = self.run_or(&[
                "timeline",
                "clips",
                "--track",
                track_id,
                "--limit",
                &MAX_PAGE.to_string(),
            ])?;
            let mut entry = track.clone();
            if let Some(object) = entry.as_object_mut() {
                object.insert(
                    "clips".to_owned(),
                    clips
                        .get("timeline_clip_page_v2")
                        .and_then(|page| page.get("items"))
                        .cloned()
                        .unwrap_or_else(|| json!([])),
                );
            }
            combined.push(entry);
        }
        let settings = self.run_or(&["timeline", "settings"])?;
        let markers = self.run_or(&["timeline", "markers", "--limit", "100"])?;
        let summary = json!({
            "project_id": tracks.get("project_id").cloned().unwrap_or(Value::Null),
            "project_instance_id": tracks
                .get("project_instance_id")
                .cloned()
                .unwrap_or(Value::Null),
            "project_revision": tracks
                .get("project_revision")
                .cloned()
                .unwrap_or(Value::Null),
            "name": tracks.get("name").cloned().unwrap_or(Value::Null),
        });
        pretty(json!({
            "summary": summary,
            "frame_rate": settings
                .get("timeline_sequence_settings")
                .and_then(|settings| settings.get("sequence_frame_rate"))
                .cloned()
                .unwrap_or(Value::Null),
            "tracks": combined,
            "markers": markers
                .get("timeline_marker_page")
                .and_then(|page| page.get("items"))
                .cloned()
                .unwrap_or_else(|| json!([])),
        }))
    }

    fn run_cli(&self, arguments: &Value) -> Result<String, String> {
        let Some(values) = arguments.get("args").and_then(Value::as_array) else {
            return Err("args must be an array of CLI argument strings".to_owned());
        };
        if values.is_empty() {
            return Err("args must not be empty".to_owned());
        }
        let mut args = Vec::with_capacity(values.len());
        for value in values {
            let Some(text) = value.as_str() else {
                return Err("args must contain only strings".to_owned());
            };
            if matches!(text, "--attach" | "--json") {
                return Err(format!("{text} is added automatically; omit it from args"));
            }
            args.push(text.to_owned());
        }
        if wants_text_help(&args) || is_sessionless_command(&args) {
            return self.run_or_text(&args, is_sessionless_command(&args));
        }
        self.run_or_owned(&args).and_then(pretty)
    }

    /// A help or catalog question does not need an attached project, and the CLI
    /// deliberately refuses `--attach` on those verbs. Running them through the
    /// attaching path made the MCP tool's own description ("any or CLI verb")
    /// false: an agent told to inspect the commands got `unknown option:
    /// --attach` back. These answers are text, not the CLI's JSON, so they are
    /// returned verbatim.
    fn run_or_text(&self, args: &[String], add_json: bool) -> Result<String, String> {
        let executable = std::env::current_exe()
            .map_err(|error| format!("could not locate the or executable: {error}"))?;
        let mut command = Command::new(executable);
        command.args(args);
        if add_json {
            command.arg("--json");
        }
        let output = command
            .output()
            .map_err(|error| format!("could not run the or CLI: {error}"))?;
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        if !output.status.success() {
            let message = if stderr.trim().is_empty() {
                stdout.trim()
            } else {
                stderr.trim()
            };
            return Err(if message.is_empty() {
                format!("the or CLI exited with {}", output.status)
            } else {
                message.to_owned()
            });
        }
        Ok(stdout.trim_end().to_owned())
    }

    fn pointer_state(&self) -> Option<Value> {
        let path = self.pointer.as_ref()?;
        let text = std::fs::read_to_string(path).ok()?;
        serde_json::from_str(&text).ok()
    }

    fn descriptor(&self) -> Result<PathBuf, String> {
        if let Some(descriptor) = &self.descriptor {
            return Ok(descriptor.clone());
        }
        let pointer = self
            .pointer
            .as_ref()
            .ok_or_else(|| "no descriptor is configured".to_owned())?;
        let text = std::fs::read_to_string(pointer).map_err(|error| {
            format!(
                "No Opencut Reinforced project is open (could not read {}: {error}).",
                pointer.display()
            )
        })?;
        let value: Value = serde_json::from_str(&text)
            .map_err(|error| format!("the session pointer is invalid: {error}"))?;
        let descriptor = value
            .get("descriptor_path")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if descriptor.is_empty() {
            return Err("No Opencut Reinforced project is open.".to_owned());
        }
        Ok(PathBuf::from(descriptor))
    }

    fn run_or(&self, args: &[&str]) -> Result<Value, String> {
        let owned: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
        self.run_or_owned(&owned)
    }

    /// The path to attach through, which is the pointer when there is one.
    ///
    /// Attaching through the descriptor is enough to reach the session, but the
    /// CLI reads app-level facts — the motion library, the project path — from the
    /// *pointer*, so a server started with `--pointer` must pass the pointer on or
    /// every verb that needs one of those facts fails with "records no motion
    /// library". Passing the descriptor here was that bug: it worked only while the
    /// MCP server wrapped each verb itself, because the wrapper resolved the
    /// library directly.
    fn attach_path(&self) -> Result<PathBuf, String> {
        if let Some(pointer) = &self.pointer {
            return Ok(pointer.clone());
        }
        self.descriptor()
    }

    fn run_or_owned(&self, args: &[String]) -> Result<Value, String> {
        let descriptor = self.descriptor()?;
        if !descriptor.exists() {
            return Err(
                "The Opencut Reinforced session is not running. Reopen the project and try again."
                    .to_owned(),
            );
        }
        let attach = self.attach_path()?;
        let executable = std::env::current_exe()
            .map_err(|error| format!("could not locate the or executable: {error}"))?;
        // `--attach` and `--json` are for `or`, so they go BEFORE a `--` separator.
        // Appending them at the end put them on the far side of it — inside the command
        // line the verb hands to a companion (`or tools run|start|provenance write`) —
        // where the tool either rejected them or ran them as its own arguments, and the
        // verb's own answer came back as text instead of JSON.
        // `--attach` and `--json` are for `or`, so they go BEFORE a `--` separator.
        // Appending them at the end put them on the far side of it — inside the command
        // line the verb hands to a companion (`or tools run|start|provenance write`) —
        // where the tool either rejected them or ran them as its own arguments, and the
        // verb's own answer came back as text instead of JSON. A `tools` verb reaches no
        // session, so it gets no `--attach` at all: passing one worked only while
        // `or tools` validated nothing and dropped it silently.
        let attaches = args.first().map(String::as_str) != Some("tools");
        let separator = args.iter().position(|argument| argument == "--");
        let own_end = separator.unwrap_or(args.len());
        let mut command = Command::new(executable);
        command.args(&args[..own_end]);
        if attaches {
            command.arg("--attach").arg(&attach);
        }
        command.arg("--json");
        if let Some(separator) = separator {
            command.args(&args[separator..]);
        }
        let output = command
            .output()
            .map_err(|error| format!("could not run the or CLI: {error}"))?;
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        if !output.status.success() {
            if let Ok(value) = serde_json::from_str::<Value>(&stdout)
                && let Some(error) = value.get("error")
            {
                let code = error
                    .get("code")
                    .and_then(Value::as_str)
                    .unwrap_or("INVALID_ARGUMENTS");
                let message = error
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("the edit was rejected");
                return Err(format!("{code}: {message}"));
            }
            let message = if stderr.trim().is_empty() {
                stdout.trim().to_owned()
            } else {
                stderr.trim().to_owned()
            };
            return Err(message);
        }
        serde_json::from_str(stdout.trim()).map_err(|error| {
            format!(
                "the or CLI returned invalid JSON: {error}: {}",
                stdout.trim()
            )
        })
    }
}

fn wants_text_help(args: &[String]) -> bool {
    matches!(
        args.first().map(String::as_str),
        Some("help") | Some("--help") | Some("-h")
    ) || args
        .iter()
        .take_while(|argument| argument.as_str() != "--")
        .any(|argument| argument == "--help" || argument == "-h")
}

fn is_sessionless_command(args: &[String]) -> bool {
    matches!(
        args.first().map(String::as_str),
        Some("version")
            | Some("health")
            | Some("capabilities")
            | Some("commands")
            | Some("queries")
    )
}

fn tool_definitions() -> Value {
    json!([
        {
        "name": "project_status",
        "description": "Read the open project's identity and save state: name, ids, revision, dirty (unsaved edits) and project file path. Call this first when you need to orient yourself; editing verbs are on the or CLI, which is the default surface.",
        "inputSchema": empty_schema(),
        },
        {
        "name": "timeline_overview",
        "description": "Read the whole timeline: sequence frame rate, tracks with their clips, and markers. Times are exact rational seconds. Use this before editing so track_id, clip_id, media_id and durations are real values.",
        "inputSchema": empty_schema(),
        },
        {
        "name": "run_cli",
        "description": "Run any `or` CLI verb against the live project and return its answer. `args` is the argument list without the binary name, --attach or --json (both are added for project verbs). Help and the command catalog work too: call [\"commands\"] to list every verb, and [\"timeline\", \"add-track\", \"--help\"] for one verb's flags. This is the complete escape hatch: every CLI capability is reachable here, including project rename, recovery, snap, slip/roll/slide, track state and markers. Prefer a first-class tool when one exists.",
        "inputSchema": object_schema(json!({
        "args": {"type": "array", "items": {"type": "string"}, "description": "e.g. [\"timeline\", \"settings\"] or [\"timeline\", \"slip-clip\", \"--clip\", CLIP_ID, \"--delta\", \"1/10\"]."}
        }), &["args"]),
        },
    ])
}

fn empty_schema() -> Value {
    object_schema(json!({}), &[])
}

fn object_schema(properties: Value, required: &[&str]) -> Value {
    json!({
        "type": "object",
        "properties": properties,
        "required": required,
        "additionalProperties": false,
    })
}

fn pretty(value: Value) -> Result<String, String> {
    serde_json::to_string_pretty(&value)
        .map_err(|error| format!("could not encode the tool result: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The tool list is the CLI plus three things the CLI cannot express.
    ///
    /// Part H's rule: an MCP tool that only wraps one CLI command is a duplicate,
    /// and a duplicate is a second description of one behaviour that drifts. What
    /// survives here is what `or` genuinely lacks — a merged identity+save-state
    /// read, a whole-timeline read that pages per track, and an arbitrary-verb
    /// escape hatch — so an agent has one place to look and no tool whose
    /// description can disagree with the verb behind it.
    #[test]
    fn the_tool_list_is_the_cli_plus_what_the_cli_cannot_express() {
        let tools = tool_definitions();
        let mut names: Vec<&str> = tools
            .as_array()
            .expect("tool definitions are a list")
            .iter()
            .filter_map(|tool| tool.get("name").and_then(Value::as_str))
            .collect();
        names.sort_unstable();
        assert_eq!(
            names,
            vec!["project_status", "run_cli", "timeline_overview"]
        );

        let check = |name: &str, required: &[&str]| {
            let tool = tools
                .as_array()
                .unwrap()
                .iter()
                .find(|tool| tool["name"] == name)
                .unwrap_or_else(|| panic!("{name} is defined"));
            assert_eq!(tool["inputSchema"]["type"], "object", "{name}");
            assert_eq!(tool["inputSchema"]["required"], json!(required), "{name}");
        };
        check("project_status", &[]);
        check("timeline_overview", &[]);
        check("run_cli", &["args"]);
    }

    /// A removed tool is gone, not merely unlisted — a stale name must not work.
    #[test]
    fn a_removed_tool_is_not_reachable_by_name() {
        let server = Server {
            descriptor: None,
            pointer: None,
        };
        for name in [
            "save",
            "undo",
            "insert_clip",
            "set_clip_visual",
            "media_get",
            "export_start",
            "motion_asset_list",
            "tools_list",
        ] {
            let error = server
                .call_tool(name, &json!({}))
                .expect_err("a removed tool must not answer");
            assert!(
                error.contains("unknown tool"),
                "{name} answered instead of refusing: {error}"
            );
        }
    }
}
