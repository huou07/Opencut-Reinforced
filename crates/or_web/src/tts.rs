//! Host-side narration for the browser surface.
//!
//! A browser cannot run `espeak-ng` itself, and a WAV written in the page's
//! virtual filesystem cannot be imported by the host. The page therefore asks
//! the host that already owns the project to synthesize the script; the files
//! land in the user's data folder and every later step (media import, timeline
//! placement, caption import) is the same validated core path the window uses.

use std::{
    env, fs,
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use crate::http::{Request, Response};

const MAX_SCRIPT_LINES: usize = 300;
const MAX_LINE_BYTES: usize = 8 * 1024;
const MIN_RATE: i64 = 90;
const MAX_RATE: i64 = 400;
const MAX_GAP_MS: i64 = 10_000;
const SPEECH_TIMEOUT: Duration = Duration::from_secs(120);

/// The installed local voices a person can choose from.
pub(crate) fn voices() -> Response {
    let Some(program) = espeak_program() else {
        return Response::error(
            503,
            "WEB_TTS_UNAVAILABLE",
            "espeak-ng is not installed on the host; install it to use local narration.",
        );
    };
    let output = match Command::new(&program).arg("--voices").output() {
        Ok(output) if output.status.success() => output,
        Ok(output) => {
            return Response::error(
                503,
                "WEB_TTS_UNAVAILABLE",
                &format!(
                    "{} could not list voices: {}",
                    program.display(),
                    String::from_utf8_lossy(&output.stderr).trim()
                ),
            );
        }
        Err(error) => {
            return Response::error(
                503,
                "WEB_TTS_UNAVAILABLE",
                &format!("{} could not start: {error}", program.display()),
            );
        }
    };
    let mut seen = std::collections::HashSet::new();
    let mut voices = Vec::new();
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        let columns: Vec<&str> = line.split_whitespace().collect();
        if columns.len() < 4 || columns[0] == "Pty" {
            continue;
        }
        // espeak-ng -v takes the language/voice id in column 2 (`en-us`), not
        // the human name in column 4. The window's list had the same mismatch
        // and every synthesis then failed with "voice does not exist".
        let language = columns[1];
        if !seen.insert(language.to_owned()) {
            continue;
        }
        voices.push(serde_json::json!({
            "name": language,
            "locale": language,
        }));
    }
    if voices.is_empty() {
        return Response::error(
            503,
            "WEB_TTS_UNAVAILABLE",
            "espeak-ng listed no installed voices.",
        );
    }
    Response::json(
        200,
        serde_json::json!({ "voices": voices })
            .to_string()
            .into_bytes(),
    )
}

/// Speaks every non-empty line into host WAV files and answers their spans.
pub(crate) fn synthesize(request: &Request) -> Response {
    let Some(body) = request.json() else {
        return Response::error(
            400,
            "WEB_INVALID_BODY",
            "the body must be {\"lines\": [...], \"voice\": ...}",
        );
    };
    let lines: Vec<String> = body
        .get("lines")
        .and_then(|value| value.as_array())
        .map(|values| {
            values
                .iter()
                .filter_map(|value| value.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    if lines.is_empty() || lines.len() > MAX_SCRIPT_LINES {
        return Response::error(
            400,
            "WEB_INVALID_BODY",
            "the script must contain 1-300 lines",
        );
    }
    let voice = body
        .get("voice")
        .and_then(|value| value.as_str())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("en-us");
    let rate = body
        .get("rate")
        .and_then(|value| value.as_i64())
        .unwrap_or(180);
    if !(MIN_RATE..=MAX_RATE).contains(&rate) {
        return Response::error(
            400,
            "WEB_TTS_INVALID_RATE",
            "the speaking rate must be 90-400 words per minute",
        );
    }
    let gap_ms = body
        .get("gap_ms")
        .and_then(|value| value.as_i64())
        .unwrap_or(250)
        .clamp(0, MAX_GAP_MS) as u64;
    if lines.iter().any(|line| line.len() > MAX_LINE_BYTES) {
        return Response::error(400, "WEB_TTS_LINE_TOO_LONG", "a narration line is too long");
    }
    let Some(program) = espeak_program() else {
        return Response::error(
            503,
            "WEB_TTS_UNAVAILABLE",
            "espeak-ng is not installed on the host; install it to use local narration.",
        );
    };
    let Some(root) = app_data_root() else {
        return Response::error(
            503,
            "WEB_TTS_UNAVAILABLE",
            "the host has no per-user data folder for narration",
        );
    };
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let directory = root.join("voiceover").join(format!("{stamp}"));
    if let Err(error) = fs::create_dir_all(&directory) {
        return Response::error(
            503,
            "WEB_TTS_UNAVAILABLE",
            &format!("the narration folder could not be created: {error}"),
        );
    }
    let mut cursor = 0u64;
    let mut result = Vec::new();
    for (position, raw) in lines.iter().enumerate() {
        let text = raw.trim();
        if text.is_empty() {
            continue;
        }
        let index = position + 1;
        let file = directory.join(format!("line-{index}.wav"));
        if let Err(message) = speak(&program, voice, rate as u32, text, &file) {
            return Response::error(503, "WEB_TTS_FAILED", &message);
        }
        let duration = match wav_duration_ms(&file) {
            Ok(duration) if duration > 0 => duration,
            Ok(_) => {
                return Response::error(
                    503,
                    "WEB_TTS_FAILED",
                    "the voice wrote a WAV with no duration",
                );
            }
            Err(message) => return Response::error(503, "WEB_TTS_FAILED", &message),
        };
        let start_ms = cursor;
        let end_ms = start_ms.saturating_add(duration);
        cursor = end_ms.saturating_add(gap_ms);
        result.push(serde_json::json!({
            "index": index,
            "text": text,
            "caption": text,
            "path": file.to_string_lossy(),
            "start_ms": start_ms,
            "end_ms": end_ms,
        }));
    }
    if result.is_empty() {
        return Response::error(
            400,
            "WEB_INVALID_BODY",
            "the script has no non-empty speaking line",
        );
    }
    Response::json(
        200,
        serde_json::json!({
            "directory": directory.to_string_lossy(),
            "lines": result,
        })
        .to_string()
        .into_bytes(),
    )
}

/// Speaks one short sample and returns the WAV bytes, so the browser can play
/// it without the host holding an audio output.
pub(crate) fn preview(request: &Request) -> Response {
    let Some(body) = request.json() else {
        return Response::error(400, "WEB_INVALID_BODY", "the body must carry text");
    };
    let text = body
        .get("text")
        .and_then(|value| value.as_str())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("");
    if text.is_empty() {
        return Response::error(400, "WEB_TTS_INVALID_TEXT", "there is nothing to speak");
    }
    let text: String = text.chars().take(240).collect();
    let voice = body
        .get("voice")
        .and_then(|value| value.as_str())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("en-us");
    let rate = body
        .get("rate")
        .and_then(|value| value.as_i64())
        .unwrap_or(180)
        .clamp(MIN_RATE, MAX_RATE) as u32;
    let Some(program) = espeak_program() else {
        return Response::error(
            503,
            "WEB_TTS_UNAVAILABLE",
            "espeak-ng is not installed on the host; install it to use local narration.",
        );
    };
    let Some(root) = app_data_root() else {
        return Response::error(
            503,
            "WEB_TTS_UNAVAILABLE",
            "the host has no per-user data folder for narration",
        );
    };
    let directory = root.join("voiceover");
    if let Err(error) = fs::create_dir_all(&directory) {
        return Response::error(
            503,
            "WEB_TTS_UNAVAILABLE",
            &format!("the narration folder could not be created: {error}"),
        );
    }
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_micros();
    let file = directory.join(format!("preview-{stamp}.wav"));
    if let Err(message) = speak(&program, voice, rate, &text, &file) {
        return Response::error(503, "WEB_TTS_FAILED", &message);
    }
    let bytes = match fs::read(&file) {
        Ok(bytes) => bytes,
        Err(error) => {
            return Response::error(
                503,
                "WEB_TTS_FAILED",
                &format!("the preview could not be read: {error}"),
            );
        }
    };
    let _ = fs::remove_file(&file);
    Response::WithHeaders {
        status: 200,
        content_type: "audio/wav",
        headers: vec![("Cache-Control", "no-store".to_owned())],
        body: bytes,
    }
}

fn speak(program: &Path, voice: &str, rate: u32, text: &str, output: &Path) -> Result<(), String> {
    let spoken = if text.starts_with('-') {
        format!(" {text}")
    } else {
        text.to_owned()
    };
    let mut child = Command::new(program)
        .arg("-v")
        .arg(voice)
        .arg("-s")
        .arg(rate.to_string())
        .arg("-w")
        .arg(output)
        .arg(spoken)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("{} could not start: {error}", program.display()))?;
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let mut stderr = String::new();
                if let Some(mut handle) = child.stderr.take() {
                    let _ = handle.read_to_string(&mut stderr);
                }
                if status.success() {
                    return Ok(());
                }
                let detail = stderr.trim();
                return Err(format!(
                    "{} failed to speak: {}",
                    program.display(),
                    if detail.is_empty() {
                        "exit without a message"
                    } else {
                        detail
                    }
                ));
            }
            Ok(None) if started.elapsed() >= SPEECH_TIMEOUT => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!(
                    "{} did not finish speaking within 120 seconds",
                    program.display()
                ));
            }
            Ok(None) => thread::sleep(Duration::from_millis(25)),
            Err(error) => {
                let _ = child.kill();
                return Err(format!(
                    "{} could not be waited for: {error}",
                    program.display()
                ));
            }
        }
    }
}

fn espeak_program() -> Option<PathBuf> {
    if let Some(path) = env::var_os("OR_ESPEAK_PATH").filter(|value| !value.is_empty()) {
        let path = PathBuf::from(path);
        if path.is_file() {
            return Some(path);
        }
    }
    for candidate in ["/usr/bin/espeak-ng", "/usr/bin/espeak"] {
        let path = PathBuf::from(candidate);
        if path.is_file() {
            return Some(path);
        }
    }
    for name in ["espeak-ng", "espeak"] {
        if let Some(paths) = env::var_os("PATH") {
            for directory in env::split_paths(&paths) {
                let candidate = directory.join(name);
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    None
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

/// The duration of the 16-bit PCM WAV espeak wrote, from its own header.
fn wav_duration_ms(path: &Path) -> Result<u64, String> {
    let bytes = fs::read(path).map_err(|error| format!("the WAV could not be read: {error}"))?;
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("the voice did not write a RIFF/WAVE file".to_owned());
    }
    let mut offset = 12usize;
    let mut byte_rate = 0u32;
    let mut data_size = 0u64;
    while offset + 8 <= bytes.len() {
        let id = &bytes[offset..offset + 4];
        let size = u32::from_le_bytes(
            bytes[offset + 4..offset + 8]
                .try_into()
                .map_err(|_| "the WAV header is truncated".to_owned())?,
        ) as usize;
        let body = offset + 8;
        if id == b"fmt " && size >= 16 && body + 16 <= bytes.len() {
            byte_rate = u32::from_le_bytes(
                bytes[body + 8..body + 12]
                    .try_into()
                    .map_err(|_| "the WAV format is truncated".to_owned())?,
            );
        } else if id == b"data" {
            data_size = size as u64;
        }
        let next = body
            .checked_add(size)
            .and_then(|value| value.checked_add(size & 1))
            .ok_or_else(|| "the WAV header is too large".to_owned())?;
        if next <= offset {
            break;
        }
        offset = next;
    }
    if byte_rate == 0 || data_size == 0 {
        return Err("the WAV has no PCM audio data".to_owned());
    }
    Ok(data_size
        .saturating_mul(1_000)
        .checked_div(u64::from(byte_rate))
        .unwrap_or(0))
}
