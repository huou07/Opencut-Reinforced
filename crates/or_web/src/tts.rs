//! Host-side narration for the browser surface.
//!
//! A browser cannot run `espeak-ng` itself, and a WAV written in the page's
//! virtual filesystem cannot be imported by the host. The page therefore asks
//! the host that already owns the project to synthesize the script; the files
//! land in the user's data folder and every later step (media import, timeline
//! placement, caption import) is the same validated core path the window uses.

use std::{
    env, fs,
    io::{BufRead, BufReader, Read, Write},
    net::TcpStream,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{Mutex, OnceLock},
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
const LOCAL_TTS_BASE: &str = "http://127.0.0.1:8000";
const LOCAL_VOICE_PREFIX: &str = "Local · ";
const LOCAL_METADATA_TIMEOUT: Duration = Duration::from_secs(2);
const LOCAL_SPEECH_TIMEOUT: Duration = Duration::from_secs(300);

/// The installed local voices a person can choose from.
pub(crate) fn voices() -> Response {
    let mut seen = std::collections::HashSet::new();
    let mut voices = Vec::new();
    if let Ok(local) = local_voices() {
        for voice in local {
            let name = local_voice_name(&voice);
            if !seen.insert(name.clone()) {
                continue;
            }
            voices.push(serde_json::json!({
                "name": name,
                "locale": "vi_VN",
            }));
        }
    }
    let mut espeak_error: Option<String> = None;
    match system_voice_program() {
        Some(SystemVoice::Say(program)) => {
            match Command::new(&program).args(["-v", "?"]).output() {
                Ok(output) if output.status.success() => {
                    for (name, locale) in parse_say_voices(&String::from_utf8_lossy(&output.stdout))
                    {
                        if !seen.insert(name.clone()) {
                            continue;
                        }
                        voices.push(serde_json::json!({
                            "name": name,
                            "locale": locale,
                        }));
                    }
                }
                Ok(output) => {
                    espeak_error = Some(format!(
                        "{} could not list voices: {}",
                        program.display(),
                        String::from_utf8_lossy(&output.stderr).trim()
                    ));
                }
                Err(error) => {
                    espeak_error = Some(format!("{} could not start: {error}", program.display()));
                }
            }
        }
        Some(SystemVoice::Sapi(program)) => match sapi_list_voices(&program) {
            Ok(list) => {
                for (name, locale) in list {
                    if !seen.insert(name.clone()) {
                        continue;
                    }
                    voices.push(serde_json::json!({
                        "name": name,
                        "locale": locale,
                    }));
                }
            }
            Err(error) => espeak_error = Some(error),
        },
        Some(SystemVoice::Espeak(program)) => match Command::new(&program).arg("--voices").output()
        {
            Ok(output) if output.status.success() => {
                for line in String::from_utf8_lossy(&output.stdout).lines() {
                    let columns: Vec<&str> = line.split_whitespace().collect();
                    if columns.len() < 4 || columns[0] == "Pty" {
                        continue;
                    }
                    // espeak-ng -v takes the language/voice id in column 2 (`en-us`),
                    // not the human name in column 4. The window's list had the same
                    // mismatch and every synthesis then failed with "voice does not exist".
                    let language = columns[1];
                    if !seen.insert(language.to_owned()) {
                        continue;
                    }
                    voices.push(serde_json::json!({
                        "name": language,
                        "locale": language,
                    }));
                }
            }
            Ok(output) => {
                espeak_error = Some(format!(
                    "{} could not list voices: {}",
                    program.display(),
                    String::from_utf8_lossy(&output.stderr).trim()
                ));
            }
            Err(error) => {
                espeak_error = Some(format!("{} could not start: {error}", program.display()));
            }
        },
        None => {
            espeak_error = Some(system_voice_unavailable_message().to_owned());
        }
    }
    if voices.is_empty() {
        return Response::error(
            503,
            "WEB_TTS_UNAVAILABLE",
            espeak_error
                .as_deref()
                .unwrap_or("no installed voice is available and no local speech server answered"),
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

    // A voice shown in the installed picker as "Local · <name>" is spoken by
    // the host's loopback engine. The engine is the desktop's local TTS server;
    // the host only bridges the request, so the browser gets the same voice,
    // the same WAV files and the same core media import without a second
    // browser-side audio engine. The engine keeps cloned voices in memory; the
    // voice-list call restores stored clones after a restart, and the metadata
    // call here resolves the current name to its id.
    let local_voice = match voice.strip_prefix(LOCAL_VOICE_PREFIX) {
        Some(detail) => match resolve_local_voice(detail) {
            Ok(id) => Some(id),
            Err(message) => return Response::error(503, "WEB_TTS_FAILED", &message),
        },
        None => None,
    };
    let espeak = if local_voice.is_none() {
        match system_voice_program() {
            Some(program) => Some(program),
            None => {
                return Response::error(
                    503,
                    "WEB_TTS_UNAVAILABLE",
                    system_voice_unavailable_message(),
                );
            }
        }
    } else {
        None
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
        if let Some(local_id) = local_voice.as_deref() {
            let bytes = match local_speech(local_id, text) {
                Ok(bytes) => bytes,
                Err(message) => return Response::error(503, "WEB_TTS_FAILED", &message),
            };
            if let Err(error) = fs::write(&file, bytes) {
                return Response::error(
                    503,
                    "WEB_TTS_FAILED",
                    &format!("the narration file could not be written: {error}"),
                );
            }
        } else if let Some(program) = espeak.as_ref()
            && let Err(message) = speak(program, voice, rate as u32, text, &file)
        {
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
    if let Some(detail) = voice.strip_prefix(LOCAL_VOICE_PREFIX) {
        let local_id = match resolve_local_voice(detail) {
            Ok(id) => id,
            Err(message) => return Response::error(503, "WEB_TTS_FAILED", &message),
        };
        let bytes = match local_speech(&local_id, &text) {
            Ok(bytes) => bytes,
            Err(message) => return Response::error(503, "WEB_TTS_FAILED", &message),
        };
        return Response::WithHeaders {
            status: 200,
            content_type: "audio/wav",
            headers: vec![("Cache-Control", "no-store".to_owned())],
            body: bytes,
        };
    }
    let Some(program) = system_voice_program() else {
        return Response::error(
            503,
            "WEB_TTS_UNAVAILABLE",
            system_voice_unavailable_message(),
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

#[derive(Debug)]
struct LocalVoice {
    id: String,
    name: String,
}

#[derive(Debug)]
struct LocalResponse {
    status: u16,
    body: Vec<u8>,
}

fn local_voice_name(voice: &LocalVoice) -> String {
    let visible = if voice.name.is_empty() {
        &voice.id
    } else {
        &voice.name
    };
    format!("{LOCAL_VOICE_PREFIX}{visible}")
}

fn resolve_local_voice(detail: &str) -> Result<String, String> {
    let detail = detail.trim();
    if detail.is_empty() {
        return Err("The local voice name is empty.".to_owned());
    }
    let voices = local_voices()?;
    voices
        .into_iter()
        .find(|voice| voice.id == detail || voice.name == detail)
        .map(|voice| voice.id)
        .ok_or_else(|| format!("The local speech server does not offer the voice {detail}."))
}

fn local_base_url() -> String {
    env::var("OR_LOCAL_TTS_URL")
        .ok()
        .map(|value| value.trim().trim_end_matches('/').to_owned())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| LOCAL_TTS_BASE.to_owned())
}

fn local_voices_raw() -> Result<Vec<LocalVoice>, String> {
    let response = local_request(
        "GET",
        "/v1/voices",
        &[("Accept", "application/json")],
        &[],
        LOCAL_METADATA_TIMEOUT,
    )?;
    if response.status < 200 || response.status >= 300 {
        return Err(format!(
            "The local speech server refused its voice list: {}",
            local_error_message(&response)
        ));
    }
    let value: serde_json::Value = serde_json::from_slice(&response.body).map_err(|error| {
        format!("The local speech server returned an unreadable voice list: {error}")
    })?;
    let mut voices = Vec::new();
    if let Some(data) = value.get("data").and_then(|value| value.as_array()) {
        for entry in data {
            let id = entry
                .get("id")
                .and_then(|value| value.as_str())
                .map(str::trim)
                .unwrap_or("");
            if id.is_empty() {
                continue;
            }
            let name = entry
                .get("name")
                .and_then(|value| value.as_str())
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .unwrap_or(id);
            voices.push(LocalVoice {
                id: id.to_owned(),
                name: name.to_owned(),
            });
        }
    }
    Ok(voices)
}

fn local_voices() -> Result<Vec<LocalVoice>, String> {
    let mut voices = local_voices_raw()?;
    let engine = local_engine_manager().lock().unwrap().engine.clone();
    if restore_stored_voice_clones(&engine, &mut voices)
        && let Ok(refreshed) = local_voices_raw()
    {
        voices = refreshed;
    }
    Ok(voices)
}

fn local_speech(voice_id: &str, text: &str) -> Result<Vec<u8>, String> {
    let payload = serde_json::json!({
        "input": text,
        "voice": voice_id,
        "response_format": "wav",
    });
    let body = serde_json::to_vec(&payload)
        .map_err(|error| format!("The local speech request could not be encoded: {error}"))?;
    let response = local_request(
        "POST",
        "/v1/audio/speech",
        &[
            ("Content-Type", "application/json"),
            ("Accept", "audio/wav"),
        ],
        &body,
        LOCAL_SPEECH_TIMEOUT,
    )?;
    if response.status < 200 || response.status >= 300 {
        return Err(format!(
            "The local speech server could not speak: {}",
            local_error_message(&response)
        ));
    }
    if response.body.len() < 12
        || &response.body[0..4] != b"RIFF"
        || &response.body[8..12] != b"WAVE"
    {
        return Err(
            "The local speech server did not return a WAV file this build can import.".to_owned(),
        );
    }
    normalize_wav_header(response.body)
}

/// A streaming WAV writer (VieNeu) may leave the RIFF and data sizes at
/// 0xFFFFFFFF because it does not know the final length while synthesizing.
/// The browser and the media reader need truthful sizes, so patch them from
/// the bytes that are actually present. A valid concrete size is preserved.
fn normalize_wav_header(mut bytes: Vec<u8>) -> Result<Vec<u8>, String> {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("the local speech server did not return a RIFF/WAVE file".to_owned());
    }
    let riff_size = u32::from_le_bytes(
        bytes[4..8]
            .try_into()
            .map_err(|_| "the WAV header is truncated".to_owned())?,
    );
    let available = (bytes.len() - 8) as u32;
    if riff_size == u32::MAX || riff_size > available {
        bytes[4..8].copy_from_slice(&available.to_le_bytes());
    }
    let mut offset = 12usize;
    while offset + 8 <= bytes.len() {
        let is_data = &bytes[offset..offset + 4] == b"data";
        let size = u32::from_le_bytes(
            bytes[offset + 4..offset + 8]
                .try_into()
                .map_err(|_| "the WAV header is truncated".to_owned())?,
        );
        let body = offset + 8;
        let available = bytes.len() - body;
        let actual = if size == u32::MAX || size as usize > available {
            available
        } else {
            size as usize
        };
        if is_data {
            if size as usize != actual {
                bytes[offset + 4..offset + 8].copy_from_slice(&(actual as u32).to_le_bytes());
            }
            break;
        }
        if size as usize > available {
            break;
        }
        let next = body
            .checked_add(actual)
            .and_then(|value| value.checked_add(actual & 1))
            .ok_or_else(|| "the WAV header is too large".to_owned())?;
        if next <= offset {
            break;
        }
        offset = next;
    }
    Ok(bytes)
}

fn local_error_message(response: &LocalResponse) -> String {
    if let Ok(value) = serde_json::from_slice::<serde_json::Value>(&response.body) {
        let detail = value
            .get("error")
            .and_then(|error| error.get("message"))
            .and_then(|message| message.as_str())
            .or_else(|| value.get("detail").and_then(|detail| detail.as_str()));
        if let Some(detail) = detail {
            let one_line = detail.split_whitespace().collect::<Vec<_>>().join(" ");
            if !one_line.is_empty() {
                return one_line;
            }
        }
    }
    format!(
        "the local speech server answered with HTTP {}.",
        response.status
    )
}

fn local_request(
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &[u8],
    timeout: Duration,
) -> Result<LocalResponse, String> {
    let base = local_base_url();
    let origin = base.strip_prefix("http://").ok_or_else(|| {
        format!("The local speech server address {base} must start with http://.")
    })?;
    let (authority, base_path) = match origin.split_once('/') {
        Some((authority, rest)) => (authority, format!("/{}", rest.trim_end_matches('/'))),
        None => (origin, String::new()),
    };
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) => (
            host,
            port.parse::<u16>().map_err(|_| {
                format!("The local speech server port in {authority} is not valid.")
            })?,
        ),
        None => (authority, 80u16),
    };
    let target = format!("{base_path}{path}");
    let mut stream = TcpStream::connect((host, port))
        .map_err(|error| format!("No local speech server answered at {authority}: {error}"))?;
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));
    let mut request =
        format!("{method} {target} HTTP/1.1\r\nHost: {authority}\r\nConnection: close\r\n");
    for (name, value) in headers {
        request.push_str(&format!("{name}: {value}\r\n"));
    }
    if !body.is_empty() {
        request.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    request.push_str("\r\n");
    stream
        .write_all(request.as_bytes())
        .map_err(|error| format!("The local speech request could not be sent: {error}"))?;
    if !body.is_empty() {
        stream
            .write_all(body)
            .map_err(|error| format!("The local speech request could not be sent: {error}"))?;
    }
    stream
        .flush()
        .map_err(|error| format!("The local speech request could not be sent: {error}"))?;
    let mut reader = BufReader::new(stream);
    let mut status_line = String::new();
    reader
        .read_line(&mut status_line)
        .map_err(|error| format!("The local speech server closed before answering: {error}"))?;
    let mut parts = status_line.split_whitespace();
    let version = parts.next().unwrap_or("");
    if !version.starts_with("HTTP/") {
        return Err("The local speech server did not answer with HTTP.".to_owned());
    }
    let status = parts
        .next()
        .and_then(|value| value.parse::<u16>().ok())
        .ok_or_else(|| "The local speech server answered with an unreadable status.".to_owned())?;
    let mut transfer_chunked = false;
    let mut content_length: Option<usize> = None;
    loop {
        let mut line = String::new();
        let read = reader
            .read_line(&mut line)
            .map_err(|error| format!("The local speech server stopped mid-header: {error}"))?;
        if read == 0 {
            break;
        }
        let line = line.trim_end_matches(['\r', '\n']);
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            let name = name.trim().to_ascii_lowercase();
            let value = value.trim();
            if name == "transfer-encoding" && value.to_ascii_lowercase().contains("chunked") {
                transfer_chunked = true;
            }
            if name == "content-length" {
                content_length = value.parse::<usize>().ok();
            }
        }
    }
    let mut response_body = Vec::new();
    if transfer_chunked {
        read_chunked(&mut reader, &mut response_body)?;
    } else if let Some(length) = content_length {
        response_body.resize(length, 0);
        reader
            .read_exact(&mut response_body)
            .map_err(|error| format!("The local speech response body is incomplete: {error}"))?;
    } else {
        reader
            .read_to_end(&mut response_body)
            .map_err(|error| format!("The local speech response could not be read: {error}"))?;
    }
    Ok(LocalResponse {
        status,
        body: response_body,
    })
}

fn read_chunked(
    reader: &mut BufReader<TcpStream>,
    response_body: &mut Vec<u8>,
) -> Result<(), String> {
    loop {
        let mut size_line = String::new();
        reader
            .read_line(&mut size_line)
            .map_err(|error| format!("The local speech server stopped mid-chunk: {error}"))?;
        let size_line = size_line.trim();
        if size_line.is_empty() {
            continue;
        }
        let digits = size_line.split(';').next().unwrap_or(size_line);
        let size = usize::from_str_radix(digits, 16).map_err(|_| {
            format!("The local speech server sent an invalid chunk size: {size_line}")
        })?;
        if size == 0 {
            loop {
                let mut trailer = String::new();
                let read = reader.read_line(&mut trailer).map_err(|error| {
                    format!("The local speech server stopped mid-trailer: {error}")
                })?;
                if read == 0 || trailer.trim().is_empty() {
                    break;
                }
            }
            break;
        }
        let mut chunk = vec![0u8; size];
        reader
            .read_exact(&mut chunk)
            .map_err(|error| format!("The local speech chunk is incomplete: {error}"))?;
        response_body.extend_from_slice(&chunk);
        let mut ending = String::new();
        reader
            .read_line(&mut ending)
            .map_err(|error| format!("The local speech chunk terminator is missing: {error}"))?;
    }
    Ok(())
}

/// The system speech synthesizer on this host: `say` on macOS, `espeak-ng` on
/// the freedesktop hosts (and Windows, where it is only a fallback).
#[derive(Clone, Debug, Eq, PartialEq)]
enum SystemVoice {
    Espeak(PathBuf),
    Say(PathBuf),
    /// Windows SAPI 5 / OneCore through Windows PowerShell's `System.Speech`
    /// (the program is `powershell.exe`). The text is written to the child's
    /// UTF-8 stdin, never to the command line.
    Sapi(PathBuf),
}

impl SystemVoice {
    fn program(&self) -> &Path {
        match self {
            Self::Espeak(path) | Self::Say(path) | Self::Sapi(path) => path,
        }
    }
}

/// The Windows SAPI voice-listing script: one `Name<TAB>Locale<TAB>Gender` line
/// per installed voice, UTF-8 on stdout. Pure text so the parse is tested
/// without Windows.
pub(crate) const SAPI_LIST_VOICES_SCRIPT: &str = concat!(
    "$ErrorActionPreference='Stop'; ",
    "[Console]::OutputEncoding=[Text.Encoding]::UTF8; ",
    "Add-Type -AssemblyName System.Speech; ",
    "$s=New-Object System.Speech.Synthesis.SpeechSynthesizer; ",
    "foreach($v in $s.GetInstalledVoices()){ ",
    "$i=$v.VoiceInfo; ",
    "if($v.Enabled){ [Console]::Out.WriteLine(($i.Name + \"`t\" + $i.Culture.Name + \"`t\" + $i.Gender)) } }; ",
    "$s.Dispose()"
);

/// The Windows SAPI synthesis script: reads the utterance from UTF-8 stdin,
/// takes the voice/rate/output path from environment variables (so a path with
/// spaces or Vietnamese diacritics never goes through a command line), and
/// writes a 48 kHz PCM WAV (`SetOutputToWaveFile` uses the synthesizer's
/// default 22.05 kHz? no: SAPI 5 writes `SpeechAudioFormatInfo` 48 kHz 16-bit
/// mono when given it).
pub(crate) const SAPI_SPEAK_SCRIPT: &str = concat!(
    "$ErrorActionPreference='Stop'; ",
    "[Console]::InputEncoding=[Text.Encoding]::UTF8; ",
    "$text=[Console]::In.ReadToEnd(); ",
    "Add-Type -AssemblyName System.Speech; ",
    "$s=New-Object System.Speech.Synthesis.SpeechSynthesizer; ",
    "$v=$env:OR_SAPI_VOICE; if($v -and $v -ne 'default'){ try { $s.SelectVoice($v) } catch { Write-Error ('voice not found: ' + $v); exit 3 } }; ",
    "$r=[int]$env:OR_SAPI_RATE; if($r -lt -10){$r=-10}; if($r -gt 10){$r=10}; $s.Rate=$r; ",
    "$fmt=New-Object System.Speech.AudioFormat.SpeechAudioFormatInfo(48000,[System.Speech.AudioFormat.AudioBitsPerSample]::Sixteen,[System.Speech.AudioFormat.AudioChannel]::Mono); ",
    "$s.SetOutputToWaveFile($env:OR_SAPI_OUTPUT,$fmt); ",
    "$s.Speak($text); ",
    "$s.Dispose()"
);

/// Parses the `Name<TAB>Locale<TAB>Gender` lines of [`SAPI_LIST_VOICES_SCRIPT`].
fn parse_sapi_voices(output: &str) -> Vec<(String, String)> {
    let mut voices = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for line in output.lines() {
        let mut columns = line.split('\t');
        let Some(name) = columns
            .next()
            .map(str::trim)
            .filter(|name| !name.is_empty())
        else {
            continue;
        };
        // A SAPI line is `Name<TAB>Locale<TAB>Gender`; a line without a
        // locale column is not a voice row.
        let Some(locale) = columns
            .next()
            .map(str::trim)
            .filter(|locale| locale.contains('-') || locale.contains('_'))
        else {
            continue;
        };
        let locale = locale.replace('-', "_");
        if !seen.insert(name.to_owned()) {
            continue;
        }
        voices.push((name.to_owned(), locale));
    }
    voices
}

/// The SAPI `Rate` (-10..=10) closest to the espeak-style words-per-minute
/// `rate` the narration dialog sends (175 wpm is SAPI's normal middle).
fn sapi_rate_from_wpm(rate: u32) -> i32 {
    let delta = (rate as i64 - 175) / 12;
    delta.clamp(-10, 10) as i32
}

/// The hidden PowerShell invocation for a SAPI script: no profile, non-
/// interactive, no window. The script itself is passed as `-Command` text
/// (ASCII), never user data.
fn sapi_command(program: &Path, script: &str) -> Command {
    let mut command = Command::new(program);
    command.args([
        "-NoProfile",
        "-NonInteractive",
        "-WindowStyle",
        "Hidden",
        "-Command",
        script,
    ]);
    command
}

/// Waits for a child to exit within `timeout` and returns its captured output.
///
/// Kills the child on timeout (through `host().kill_process_tree`) so a hung
/// powershell/voice helper is never left behind.
fn wait_with_timeout(mut child: Child, timeout: Duration) -> Result<std::process::Output, String> {
    let pid = child.id();
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let stdout_reader = thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut handle) = stdout {
            let _ = handle.read_to_end(&mut bytes);
        }
        bytes
    });
    let stderr_reader = thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut handle) = stderr {
            let _ = handle.read_to_end(&mut bytes);
        }
        bytes
    });
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() >= timeout => {
                or_platform::host().kill_process_tree(pid).ok();
                let _ = child.kill();
                let _ = child.wait();
                let _ = stdout_reader.join();
                let _ = stderr_reader.join();
                return Err(format!(
                    "the helper did not finish within {} seconds",
                    timeout.as_secs()
                ));
            }
            Ok(None) => thread::sleep(Duration::from_millis(25)),
            Err(error) => {
                let _ = child.kill();
                return Err(format!("the helper could not be waited for: {error}"));
            }
        }
    };
    let stdout = stdout_reader.join().unwrap_or_default();
    let stderr = stderr_reader.join().unwrap_or_default();
    Ok(std::process::Output {
        status,
        stdout,
        stderr,
    })
}

fn sapi_list_voices(program: &Path) -> Result<Vec<(String, String)>, String> {
    let mut command = sapi_command(program, SAPI_LIST_VOICES_SCRIPT);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let child = or_platform::host()
        .spawn_child(&mut command)
        .map_err(|error| format!("SAPI could not start: {error}"))?;
    let output = wait_with_timeout(child, SPEECH_TIMEOUT)?;
    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        return Err(format!(
            "SAPI could not list voices: {}",
            if detail.is_empty() {
                "exit without a message".to_owned()
            } else {
                detail
            }
        ));
    }
    Ok(parse_sapi_voices(&String::from_utf8_lossy(&output.stdout)))
}

/// Parses `say -v ?` output: `Name   lang_REGION  # comment`.
fn parse_say_voices(output: &str) -> Vec<(String, String)> {
    let mut voices = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for line in output.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let without_comment = line.split('#').next().unwrap_or(line).trim();
        let columns: Vec<&str> = without_comment.split_whitespace().collect();
        // Names may contain spaces ("Samantha", "Siri Female"): the locale is the
        // last column that still looks like `ll_RR` / `ll-RR`.
        let Some((locale, name_columns)) = columns.split_last() else {
            continue;
        };
        if columns.len() < 2 || !locale.contains('_') && !locale.contains('-') || locale.len() < 4 {
            continue;
        }
        let name = name_columns.join(" ");
        if !seen.insert(name.clone()) {
            continue;
        }
        voices.push((name, locale.replace('-', "_")));
    }
    voices
}

/// Rewrites an espeak-ng WAV (16-bit PCM, typically 22050 Hz mono) at 48 kHz,
/// linear-interpolating the samples. A WAV that is already 48 kHz is left
/// untouched; a non-PCM or unreadable file is returned as an error rather than
/// silently kept at the wrong rate.
fn normalize_espeak_wav_to_48k(path: &Path) -> Result<(), String> {
    const TARGET_RATE: u32 = 48_000;
    let bytes =
        fs::read(path).map_err(|error| format!("the espeak WAV could not be read: {error}"))?;
    if bytes.len() < 44 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("espeak did not write a RIFF/WAVE file".to_owned());
    }
    let mut offset = 12usize;
    let mut channels = 0u16;
    let mut rate = 0u32;
    let mut data: &[u8] = &[];
    while offset + 8 <= bytes.len() {
        let id = &bytes[offset..offset + 4];
        let size = u32::from_le_bytes(
            bytes[offset + 4..offset + 8]
                .try_into()
                .map_err(|_| "the WAV header is truncated".to_owned())?,
        ) as usize;
        let body = offset + 8;
        if id == b"fmt " && size >= 16 && body + 16 <= bytes.len() {
            let format = u16::from_le_bytes([bytes[body], bytes[body + 1]]);
            channels = u16::from_le_bytes([bytes[body + 2], bytes[body + 3]]);
            rate = u32::from_le_bytes(
                bytes[body + 4..body + 8]
                    .try_into()
                    .map_err(|_| "the WAV format is truncated".to_owned())?,
            );
            let bits = u16::from_le_bytes([bytes[body + 14], bytes[body + 15]]);
            if format != 1 || bits != 16 || channels == 0 {
                return Err("espeak wrote a WAV that is not 16-bit PCM".to_owned());
            }
        } else if id == b"data" {
            let end = (body + size).min(bytes.len());
            data = &bytes[body..end];
        }
        offset = body.saturating_add(size).saturating_add(size & 1);
        if size == 0 && id != b"data" {
            break;
        }
    }
    if rate == 0 || data.is_empty() {
        return Err("the espeak WAV has no PCM audio data".to_owned());
    }
    if rate == TARGET_RATE {
        return Ok(());
    }
    let frames = data.len() / (2 * channels as usize);
    let target_frames = (frames as u64 * TARGET_RATE as u64 / rate as u64).max(1) as usize;
    let mut resampled: Vec<i16> = Vec::with_capacity(target_frames * channels as usize);
    if frames == 1 {
        // A single frame: repeat it.
        for _ in 0..target_frames {
            for channel in 0..channels as usize {
                let sample = data
                    .get(channel * 2..channel * 2 + 2)
                    .map(|pair| i16::from_le_bytes([pair[0], pair[1]]))
                    .unwrap_or(0);
                resampled.push(sample);
            }
        }
    } else {
        for frame in 0..target_frames {
            let position = frame as f64 * (frames - 1) as f64 / (target_frames - 1) as f64;
            let lower = position.floor() as usize;
            let upper = (lower + 1).min(frames - 1);
            let fraction = position - position.floor();
            for channel in 0..channels as usize {
                let at = |frame: usize| -> f32 {
                    let base = frame * channels as usize * 2 + channel * 2;
                    data.get(base..base + 2)
                        .map(|pair| i16::from_le_bytes([pair[0], pair[1]]) as f32)
                        .unwrap_or(0.0)
                };
                let value = at(lower) + (at(upper) - at(lower)) * fraction as f32;
                resampled.push(value.round().clamp(-32768.0, 32767.0) as i16);
            }
        }
    }
    let data_bytes = resampled.len() * 2;
    let byte_rate = TARGET_RATE * channels as u32 * 2;
    let mut out = Vec::with_capacity(44 + data_bytes);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&((36 + data_bytes) as u32).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&TARGET_RATE.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&(channels * 2).to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data_bytes as u32).to_le_bytes());
    for sample in resampled {
        out.extend_from_slice(&sample.to_le_bytes());
    }
    let temporary = path.with_extension("wav.tmp");
    fs::write(&temporary, &out)
        .map_err(|error| format!("the 48 kHz espeak WAV could not be written: {error}"))?;
    fs::rename(&temporary, path)
        .map_err(|error| format!("the 48 kHz espeak WAV could not be saved: {error}"))
}

fn speak(
    program: &SystemVoice,
    voice: &str,
    rate: u32,
    text: &str,
    output: &Path,
) -> Result<(), String> {
    let spoken = if text.starts_with('-') {
        format!(" {text}")
    } else {
        text.to_owned()
    };
    let mut command = if let SystemVoice::Sapi(powershell) = program {
        let mut command = sapi_command(powershell, SAPI_SPEAK_SCRIPT);
        command.env("OR_SAPI_VOICE", voice.trim());
        command.env("OR_SAPI_RATE", sapi_rate_from_wpm(rate).to_string());
        command.env("OR_SAPI_OUTPUT", output);
        command
    } else {
        Command::new(program.program())
    };
    let stdin = if matches!(program, SystemVoice::Sapi(_)) {
        // The utterance travels on stdin as UTF-8, so Vietnamese diacritics and
        // any other script survive regardless of the console code page.
        Stdio::piped()
    } else {
        Stdio::null()
    };
    match program {
        SystemVoice::Sapi(_) => {}
        SystemVoice::Espeak(_) => {
            command
                .arg("-v")
                .arg(voice)
                .arg("-s")
                .arg(rate.to_string())
                .arg("-w")
                .arg(output)
                .arg(&spoken);
        }
        SystemVoice::Say(_) => {
            // `say` takes the voice by name; its default voice is used when the
            // browser sent an espeak language id (`en-us`) that no macOS voice
            // is called.
            let trimmed = voice.trim();
            if !trimmed.is_empty() && trimmed != "default" && !trimmed.contains('-') {
                command.arg("-v").arg(trimmed);
            } else if trimmed == "en-us" || trimmed == "en_us" {
                command.arg("-v").arg("en_US");
            }
            command
                .arg("-r")
                .arg(rate.to_string())
                .arg("-o")
                .arg(output)
                .arg("--data-format=LEI16@48000")
                .arg(&spoken);
        }
    }
    command
        .stdin(stdin)
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let mut child = or_platform::host()
        .spawn_child(&mut command)
        .map_err(|error| format!("{} could not start: {error}", program.program().display()))?;
    if let SystemVoice::Sapi(_) = program
        && let Some(mut input) = child.stdin.take()
    {
        let _ = input.write_all(spoken.as_bytes());
        // dropping the handle closes the pipe, ending `[Console]::In.ReadToEnd()`.
    }
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let mut stderr = String::new();
                if let Some(mut handle) = child.stderr.take() {
                    let _ = handle.read_to_string(&mut stderr);
                }
                if status.success() {
                    // espeak-ng writes its voice at the engine's own 22050 Hz.
                    // Every other system voice (macOS `say` via
                    // `--data-format=LEI16@48000`, Windows SAPI at 48000) and the
                    // local speech engines deliver 48 kHz, and the narration
                    // timeline is 48 kHz: normalise the espeak output so one
                    // pack of line WAVs is not a mix of sample rates.
                    if matches!(program, SystemVoice::Espeak(_)) {
                        normalize_espeak_wav_to_48k(output)?;
                    }
                    return Ok(());
                }
                let detail = stderr.trim();
                return Err(format!(
                    "{} failed to speak: {}",
                    program.program().display(),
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
                    program.program().display()
                ));
            }
            Ok(None) => thread::sleep(Duration::from_millis(25)),
            Err(error) => {
                let _ = child.kill();
                return Err(format!(
                    "{} could not be waited for: {error}",
                    program.program().display()
                ));
            }
        }
    }
}

/// The sentence a surface gets when no system voice program is available.
///
/// Inside the Flatpak a `sudo apt install espeak-ng` hint is useless (no apt in
/// the sandbox); the message points at the local speech engine (VieNeu) that
/// installs from the voiceover dialog instead (2026-12-30 audit). macOS ships
/// `/usr/bin/say`; a missing one is a broken host, never an `apt` hint.
fn system_voice_unavailable_message() -> &'static str {
    if or_platform::host().identity().os == or_platform::OsFamily::MacOs {
        "The macOS system voice (say) is unavailable. Choose the local speech engine (VieNeu) instead."
    } else if or_platform::host().identity().os == or_platform::OsFamily::Windows {
        "The Windows system voice (SAPI) is unavailable, or no SAPI voice is installed on this Windows image. Choose the local speech engine (VieNeu) instead."
    } else if or_platform::is_flatpak_sandbox() {
        "The system voice is unavailable in this Flatpak. Choose the local speech engine (VieNeu) instead."
    } else {
        "espeak-ng is not installed on the host; install it to use installed narration."
    }
}

fn system_voice_program() -> Option<SystemVoice> {
    let adapter = or_platform::host();
    // The OS adapter answers first when it knows the platform synthesizer
    // (macOS `say`, Windows SAPI through PowerShell). Linux keeps the espeak
    // discovery below.
    if let Some(found) = adapter.system_voice_program() {
        return Some(match found.kind {
            or_platform::SystemVoiceKind::Say => SystemVoice::Say(found.program),
            or_platform::SystemVoiceKind::Espeak => SystemVoice::Espeak(found.program),
            or_platform::SystemVoiceKind::Sapi => SystemVoice::Sapi(found.program),
        });
    }
    if adapter.identity().os == or_platform::OsFamily::MacOs {
        // macOS always has `/usr/bin/say`; the adapter's search dirs include
        // `/usr/bin`, and an explicit override exists for a test lane.
        if let Some(path) = env::var_os("OR_SAY_PATH").filter(|value| !value.is_empty()) {
            let path = PathBuf::from(path);
            if path.is_file() {
                return Some(SystemVoice::Say(path));
            }
        }
        return adapter.find_program("say").map(SystemVoice::Say);
    }
    if let Some(path) = env::var_os("OR_ESPEAK_PATH").filter(|value| !value.is_empty()) {
        let path = PathBuf::from(path);
        if path.is_file() {
            return Some(SystemVoice::Espeak(path));
        }
    }
    for name in ["espeak-ng", "espeak"] {
        if let Some(path) = adapter.find_program(name) {
            return Some(SystemVoice::Espeak(path));
        }
    }
    None
}

fn app_data_root() -> Option<PathBuf> {
    // macOS uses the one bundle-id root (`io.github.huou07.orApp`, honouring
    // `OR_DATA_ROOT`); Linux keeps the existing `opencut-reinforced` folder.
    or_platform::host().app_data_root()
}

/// The duration of the 16-bit PCM WAV written by espeak or the local server.
fn wav_duration_ms(path: &Path) -> Result<u64, String> {
    let bytes = fs::read(path).map_err(|error| format!("the WAV could not be read: {error}"))?;
    wav_duration_ms_bytes(&bytes)
}

fn wav_duration_ms_bytes(bytes: &[u8]) -> Result<u64, String> {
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
            let remaining = bytes.len().saturating_sub(body) as u64;
            data_size = if size as u64 > remaining {
                remaining
            } else {
                size as u64
            };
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

#[derive(Clone, Copy)]
struct LocalEngineSpec {
    id: &'static str,
    label: &'static str,
    description: &'static str,
    repository: &'static str,
    /// Branch or tag the source archive is fetched from when `git` is not
    /// available; empty means the repository's default branch (`main`).
    repository_ref: &'static str,
    homepage: &'static str,
    install_args: &'static [&'static str],
    start_args: &'static [&'static str],
    installable: bool,
}

const LOCAL_ENGINE_SPECS: [LocalEngineSpec; 2] = [
    LocalEngineSpec {
        id: "vieneu",
        label: "VieNeu-TTS (Vietnamese)",
        description: "OpenAI-compatible Vietnamese speech with voice cloning. Downloads the engine on first use; no account or key.",
        repository: "https://github.com/pnnbao97/VieNeu-TTS.git",
        repository_ref: "main",
        homepage: "https://github.com/pnnbao97/VieNeu-TTS",
        install_args: &["sync"],
        start_args: &["run", "python", "apps/openai_speech.py"],
        installable: true,
    },
    LocalEngineSpec {
        id: "custom",
        label: "Custom OpenAI-compatible server",
        description: "Any loopback server that answers GET /health and POST /v1/audio/speech. Choose this for Kokoro, Chatterbox, Piper wrappers or your own engine.",
        repository: "",
        repository_ref: "",
        homepage: "",
        install_args: &[],
        start_args: &[],
        installable: false,
    },
];

struct LocalEngineManager {
    child: Option<Child>,
    engine: String,
    error: Option<String>,
    installing: bool,
    install_engine: Option<String>,
    install_error: Option<String>,
    group: bool,
}

fn local_engine_manager() -> &'static Mutex<LocalEngineManager> {
    static MANAGER: OnceLock<Mutex<LocalEngineManager>> = OnceLock::new();
    MANAGER.get_or_init(|| {
        Mutex::new(LocalEngineManager {
            child: None,
            engine: "vieneu".to_owned(),
            error: None,
            installing: false,
            install_engine: None,
            install_error: None,
            group: false,
        })
    })
}

fn local_engine_spec(id: &str) -> Option<LocalEngineSpec> {
    LOCAL_ENGINE_SPECS
        .iter()
        .copied()
        .find(|spec| spec.id == id)
}

fn find_program(name: &str) -> Option<PathBuf> {
    find_program_in(
        name,
        env::var_os("PATH").as_deref(),
        env::var_os("HOME")
            .or_else(|| env::var_os("USERPROFILE"))
            .map(PathBuf::from)
            .as_deref(),
    )
}

/// Finds `name` on `path`, then in the per-user installer folders `uv` and
/// `pip --user` write to (`$HOME/.local/bin`, `$HOME/.cargo/bin`).
///
/// Pure so the answer `ensure_uv` depends on after bootstrapping `uv` can be
/// tested without changing the process environment. The 2026-12-30 audit
/// carried two contradictory notes about this lookup; this is the one rule both
/// the desktop Dart `HostPlatform.findExecutable` and this function follow.
fn find_program_in(
    name: &str,
    path: Option<&std::ffi::OsStr>,
    home: Option<&Path>,
) -> Option<PathBuf> {
    let mut directories: Vec<PathBuf> = Vec::new();
    if let Some(paths) = path {
        directories.extend(env::split_paths(paths));
    }
    if let Some(home) = home {
        directories.push(home.join(".local/bin"));
        directories.push(home.join(".cargo/bin"));
    }
    // The adapter's standard optional-tool folders (Windows: `%LOCALAPPDATA%\Programs`,
    // `%APPDATA%\npm`, `%SystemRoot%\System32`; macOS: Homebrew; Linux: `/usr/local/bin`).
    directories.extend(or_platform::host().program_search_directories());
    // PATHEXT-aware: `uv` resolves `uv.exe`/`uv.cmd` on Windows and the bare
    // name on POSIX. Never used for a runtime link dependency.
    or_platform::find_in_directories(&directories, name)
}

/// The source archive URL for an engine's repository at `repository_ref`.
///
/// The GitHub tarball endpoint redirects to codeload and needs no `git`; the
/// archive unpacks with one top-level folder that `--strip-components=1`
/// removes. Empty when the repository is not a GitHub HTTPS URL (the custom
/// server has none).
fn repository_archive_url(repository: &str, repository_ref: &str) -> Option<String> {
    let trimmed = repository.trim().trim_end_matches('/');
    let base = trimmed.strip_suffix(".git").unwrap_or(trimmed);
    let rest = base.strip_prefix("https://github.com/")?;
    let mut parts = rest.split('/');
    let owner = parts.next().filter(|value| !value.is_empty())?;
    let repo = parts.next().filter(|value| !value.is_empty())?;
    if parts.next().is_some() {
        return None;
    }
    let reference = if repository_ref.trim().is_empty() {
        "main"
    } else {
        repository_ref.trim()
    };
    Some(format!(
        "https://github.com/{owner}/{repo}/archive/refs/heads/{reference}.tar.gz"
    ))
}

/// Whether an engine directory holds an installed, usable engine.
///
/// The source tree (`pyproject.toml`) plus the virtual environment `uv sync`
/// creates (`.venv`) is the same rule Dart's `LocalTtsServerManager.isInstalled`
/// uses. A `.git` folder alone is not enough: a clone whose `uv sync` failed is
/// half-installed and the UI must offer the install again.
fn engine_directory_installed(directory: &Path) -> bool {
    directory.join("pyproject.toml").is_file() && directory.join(".venv").is_dir()
}

/// The canonical engine folder, migrating an engine installed by an older
/// build from the legacy `opencut-reinforced/tts/<id>` folder once.
///
/// Both the desktop Dart manager and this host keep engines under
/// `app_support_root()/tts/<id>` (Linux: `$XDG_DATA_HOME/io.github.huou07.or_app/tts/<id>`).
/// An older build put them under `$XDG_DATA_HOME/opencut-reinforced/tts/<id>`;
/// this moves that folder into place on first access so an already-installed
/// engine keeps working, and never deletes a legacy folder it could not move
/// cleanly.
fn local_engine_directory(spec: LocalEngineSpec) -> Result<PathBuf, String> {
    let root = crate::assistant::app_support_root().ok_or_else(|| {
        "the host has no application support directory for local speech engines".to_owned()
    })?;
    let canonical = root.join("tts").join(spec.id);
    if canonical.exists() {
        return Ok(canonical);
    }
    if let Some(legacy_root) = app_data_root() {
        adopt_legacy_engine(&legacy_root.join("tts").join(spec.id), &canonical);
    }
    Ok(canonical)
}

/// Moves a legacy engine folder (`opencut-reinforced/tts/<id>`) into the shared
/// support root (`io.github.huou07.or_app/tts/<id>`) when the canonical folder
/// does not exist yet. Never overwrites a canonical folder; on a rename across
/// filesystems it copies first and removes the legacy tree only after the copy
/// landed, so a failure leaves both copies rather than losing the engine.
fn adopt_legacy_engine(legacy: &Path, canonical: &Path) {
    if canonical.exists() || !legacy.is_dir() {
        return;
    }
    if let Some(parent) = canonical.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if fs::rename(legacy, canonical).is_err() && copy_engine_tree(legacy, canonical).is_ok() {
        let _ = fs::remove_dir_all(legacy);
    }
}

fn copy_engine_tree(source: &Path, target: &Path) -> std::io::Result<()> {
    fs::create_dir_all(target)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let from = entry.path();
        let to = target.join(entry.file_name());
        let kind = entry.file_type()?;
        if kind.is_dir() {
            copy_engine_tree(&from, &to)?;
        } else if kind.is_symlink() {
            if let Ok(link) = fs::read_link(&from) {
                // The host adapter creates the symlink where the OS allows it
                // unprivileged (Unix); on Windows (no SeCreateSymbolicLinkPrivilege
                // by default) the link target is copied instead.
                if or_platform::host().recreate_symlink(&link, &to).is_err() && link.is_file() {
                    let _ = fs::copy(&link, &to);
                }
            }
        } else {
            fs::copy(&from, &to)?;
        }
    }
    Ok(())
}

fn local_engine_installed(spec: LocalEngineSpec) -> bool {
    if !spec.installable {
        return true;
    }
    local_engine_directory(spec)
        .map(|directory| engine_directory_installed(&directory))
        .unwrap_or(false)
}

fn local_engine_health() -> bool {
    matches!(
        local_request(
            "GET",
            "/health",
            &[],
            &[],
            Duration::from_millis(1500),
        ),
        Ok(response) if response.status == 200
    )
}

fn local_engine_log_tail(path: &Path) -> String {
    let Ok(file) = fs::File::open(path) else {
        return String::new();
    };
    let lines: Vec<String> = BufReader::new(file).lines().map_while(Result::ok).collect();
    let start = lines.len().saturating_sub(24);
    lines[start..].join("\n")
}

fn reap_engine_child(state: &mut LocalEngineManager) {
    let exited = match state.child.as_mut() {
        Some(child) => match child.try_wait() {
            Ok(Some(status)) => Some(status.code().unwrap_or(-1)),
            Ok(None) => None,
            Err(_) => Some(-1),
        },
        None => None,
    };
    if let Some(code) = exited {
        state.child = None;
        state.error = Some(format!("the local speech server exited with code {code}"));
    }
}

fn local_engine_json(spec: LocalEngineSpec, healthy: bool) -> serde_json::Value {
    let directory = local_engine_directory(spec).unwrap_or_default();
    let installed = if !spec.installable {
        true
    } else {
        engine_directory_installed(&directory)
    };
    let uv_available = find_program("uv").is_some();
    let (owned, starting, installing, install_error, error) = {
        let mut state = local_engine_manager().lock().unwrap();
        reap_engine_child(&mut state);
        let owned = state.child.is_some() && state.engine == spec.id;
        let starting = owned && !healthy;
        let installing = state.installing && state.install_engine.as_deref() == Some(spec.id);
        let install_error = if state.install_engine.as_deref() == Some(spec.id) {
            state.install_error.clone()
        } else {
            None
        };
        let error = if state.engine == spec.id {
            state.error.clone()
        } else {
            None
        };
        (owned, starting, installing, install_error, error)
    };
    let running = owned || healthy;
    let log_tail = local_engine_log_tail(&directory.join("engine.log"));
    serde_json::json!({
        "id": spec.id,
        "label": spec.label,
        "description": spec.description,
        "repository": spec.repository,
        "homepage": spec.homepage,
        "base_url": LOCAL_TTS_BASE,
        "engine_directory": directory.to_string_lossy(),
        "installable": spec.installable,
        "installed": installed,
        "uv_available": uv_available,
        "running": running,
        "healthy": healthy,
        "owned": owned,
        "starting": starting,
        "installing": installing,
        "install_error": install_error,
        "error": error,
        "log_tail": log_tail,
    })
}

fn local_engines_payload(healthy: bool) -> serde_json::Value {
    let engines: Vec<serde_json::Value> = LOCAL_ENGINE_SPECS
        .iter()
        .copied()
        .map(|spec| local_engine_json(spec, healthy))
        .collect();
    serde_json::json!({ "engines": engines })
}

fn local_engines_response(healthy: bool) -> Response {
    Response::json(200, local_engines_payload(healthy).to_string().into_bytes())
}

pub(crate) fn local_engines() -> Response {
    local_engines_response(local_engine_health())
}

fn append_log(log: &mut fs::File, text: &str) {
    let _ = writeln!(log, "{text}");
    let _ = log.flush();
}

fn tail_text(text: &str, limit: usize) -> String {
    let characters: Vec<char> = text.chars().collect();
    let start = characters.len().saturating_sub(limit);
    characters[start..].iter().collect()
}

fn run_engine_step(
    program: &Path,
    arguments: &[String],
    directory: &Path,
    log: &mut fs::File,
    label: &str,
) -> Result<(), String> {
    let output = Command::new(program)
        .args(arguments)
        .current_dir(directory)
        .output()
        .map_err(|error| format!("{label} could not start: {error}"))?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    append_log(log, &format!("$ {label}"));
    append_log(log, &stdout);
    append_log(log, &stderr);
    if !output.status.success() {
        let detail = if stderr.trim().is_empty() {
            stdout.trim()
        } else {
            stderr.trim()
        };
        return Err(format!("{label} failed: {}", tail_text(detail, 600)));
    }
    Ok(())
}

fn ensure_uv(directory: &Path, log: &mut fs::File) -> Result<PathBuf, String> {
    if let Some(uv) = find_program("uv") {
        return Ok(uv);
    }
    append_log(log, "uv was not found; installing it for this host.");
    let shell = Path::new("/bin/sh");
    if !shell.is_file() {
        return Err("uv is not installed and this host has no /bin/sh to bootstrap it".to_owned());
    }
    let arguments = vec![
        "-c".to_owned(),
        "curl -LsSf https://astral.sh/uv/install.sh | sh".to_owned(),
    ];
    run_engine_step(shell, &arguments, directory, log, "uv installer")?;
    find_program("uv")
        .ok_or_else(|| "uv was installed but was not found on PATH or in ~/.local/bin".to_owned())
}

/// Downloads the engine's source archive with `curl` and unpacks it into
/// `directory` with `tar --strip-components=1` (no `git` on this host).
///
/// The archive lands in a temp file beside the engine folder and is removed
/// after extraction; a failed download or unpack leaves `directory` without
/// `pyproject.toml`, so `local_engine_installed` stays false and the install
/// can be retried.
fn fetch_engine_archive(
    spec: LocalEngineSpec,
    directory: &Path,
    log: &mut fs::File,
) -> Result<(), String> {
    let url = repository_archive_url(spec.repository, spec.repository_ref)
        .ok_or_else(|| "the engine repository has no downloadable GitHub archive".to_owned())?;
    let curl = find_program("curl").ok_or_else(|| {
        "curl is required to download the engine source but was not found".to_owned()
    })?;
    let tar = find_program("tar").ok_or_else(|| {
        "tar is required to unpack the engine source but was not found".to_owned()
    })?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|value| value.as_nanos())
        .unwrap_or(0);
    // Download and unpack beside the engine directory (its parent, on the same
    // volume as the installed tree), not in the OS temp directory: the archive
    // can be large (a model-heavy speech engine), `/tmp` is a small tmpfs on
    // many Linux hosts, and a cross-filesystem `rename` of the unpacked tree
    // into the engine directory would fail with EXDEV. Both the archive and the
    // staging folder are removed in this function on every return.
    let work_root = directory.parent().unwrap_or(directory);
    fs::create_dir_all(work_root)
        .map_err(|error| format!("the engine work folder could not be created: {error}"))?;
    let archive = work_root.join(format!("or-engine-{}-{stamp}.tar.gz", std::process::id()));
    let result = (|| -> Result<(), String> {
        append_log(log, &format!("downloading {url}"));
        let download_args = vec![
            "--fail".to_owned(),
            "--location".to_owned(),
            "--silent".to_owned(),
            "--show-error".to_owned(),
            "--output".to_owned(),
            archive.to_string_lossy().into_owned(),
            url,
        ];
        run_engine_step(
            &curl,
            &download_args,
            directory,
            log,
            "engine source download",
        )?;
        unpack_engine_archive(&tar, &archive, directory, log, work_root)
    })();
    let _ = fs::remove_file(&archive);
    result
}

/// Unpacks a GitHub source archive into a staging folder beside `directory`,
/// checks the source tree has `pyproject.toml`, then moves the entries into
/// `directory`. A truncated archive or a failed unpack leaves `directory` as it
/// was and removes the staging folder (2026-12-30 audit: tarball install with
/// no `git` on PATH must not leave a half-extracted engine behind).
fn unpack_engine_archive(
    tar: &Path,
    archive: &Path,
    directory: &Path,
    log: &mut fs::File,
    staging_root: &Path,
) -> Result<(), String> {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|value| value.as_nanos())
        .unwrap_or(0);
    let staging = staging_root.join(format!("or-engine-stage-{}-{stamp}", std::process::id()));
    fs::create_dir_all(&staging)
        .map_err(|error| format!("the engine staging folder could not be created: {error}"))?;
    let result = (|| -> Result<(), String> {
        let unpack_args = vec![
            "-xzf".to_owned(),
            archive.to_string_lossy().into_owned(),
            "--strip-components=1".to_owned(),
            "-C".to_owned(),
            staging.to_string_lossy().into_owned(),
        ];
        run_engine_step(tar, &unpack_args, &staging, log, "engine source unpack")?;
        if !staging.join("pyproject.toml").is_file() {
            return Err("the engine source archive had no pyproject.toml".to_owned());
        }
        move_engine_tree(&staging, directory)
    })();
    let _ = fs::remove_dir_all(&staging);
    result
}

/// Moves every entry of `source` into `target`, replacing same-named entries.
fn move_engine_tree(source: &Path, target: &Path) -> Result<(), String> {
    fs::create_dir_all(target)
        .map_err(|error| format!("the engine folder could not be created: {error}"))?;
    let entries = fs::read_dir(source).map_err(|error| error.to_string())?;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let to = target.join(&name);
        let from = entry.path();
        if entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false) {
            if to.is_dir() {
                move_engine_tree(&from, &to)?;
            } else {
                fs::rename(&from, &to).map_err(|error| error.to_string())?;
            }
        } else {
            if to.exists() {
                let _ = fs::remove_file(&to);
            }
            fs::rename(&from, &to).map_err(|error| error.to_string())?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod archive_tests {
    use super::*;

    fn tar_archive(root: &Path, folder: &str, files: &[(&str, &str)], name: &str) -> PathBuf {
        let source = root.join(folder);
        fs::create_dir_all(&source).unwrap();
        for (file, contents) in files {
            fs::write(source.join(file), contents).unwrap();
        }
        let archive = root.join(name);
        let status = Command::new("tar")
            .arg("-czf")
            .arg(&archive)
            .arg("-C")
            .arg(root)
            .arg(folder)
            .status()
            .expect("tar starts");
        assert!(status.success(), "tar failed");
        archive
    }

    #[test]
    fn a_source_archive_unpacks_into_the_engine_folder_without_leaving_staging() {
        let scratch = or_scratch::Scratch::new("or-web-engine-tarball");
        let archive = tar_archive(
            scratch.path(),
            "VieNeu-TTS-main",
            &[("pyproject.toml", "[project]\n"), ("app.py", "print(1)\n")],
            "engine.tar.gz",
        );
        let directory = scratch.path().join("engine");
        let mut log = fs::File::create(scratch.path().join("engine.log")).unwrap();
        let tar = PathBuf::from("tar");
        unpack_engine_archive(&tar, &archive, &directory, &mut log, scratch.path())
            .expect("unpacks");
        assert!(directory.join("pyproject.toml").is_file());
        assert!(directory.join("app.py").is_file());
        let leftovers: Vec<_> = fs::read_dir(scratch.path())
            .unwrap()
            .flatten()
            .filter_map(|entry| entry.file_name().into_string().ok())
            .filter(|name| name.starts_with("or-engine-stage-"))
            .collect();
        assert!(
            leftovers.is_empty(),
            "staging folders left behind: {leftovers:?}"
        );
    }

    #[test]
    fn a_broken_archive_leaves_the_engine_folder_as_it_was() {
        let scratch = or_scratch::Scratch::new("or-web-engine-tarball-broken");
        let directory = scratch.path().join("engine");
        fs::create_dir_all(&directory).unwrap();
        fs::write(directory.join("keep.txt"), "old").unwrap();
        let archive = scratch.path().join("broken.tar.gz");
        fs::write(&archive, b"not a tar archive").unwrap();
        let mut log = fs::File::create(scratch.path().join("engine.log")).unwrap();
        let tar = PathBuf::from("tar");
        let error = unpack_engine_archive(&tar, &archive, &directory, &mut log, scratch.path())
            .expect_err("a broken archive is refused");
        assert!(error.contains("engine source unpack"), "{error}");
        assert!(!directory.join("pyproject.toml").exists());
        assert_eq!(
            fs::read_to_string(directory.join("keep.txt")).unwrap(),
            "old"
        );
    }

    #[test]
    fn an_archive_without_pyproject_is_refused_and_does_not_touch_the_engine_folder() {
        let scratch = or_scratch::Scratch::new("or-web-engine-tarball-empty");
        let archive = tar_archive(
            scratch.path(),
            "VieNeu-TTS-main",
            &[("README.md", "no project file")],
            "engine.tar.gz",
        );
        let directory = scratch.path().join("engine");
        let mut log = fs::File::create(scratch.path().join("engine.log")).unwrap();
        let tar = PathBuf::from("tar");
        let error = unpack_engine_archive(&tar, &archive, &directory, &mut log, scratch.path())
            .expect_err("an archive without pyproject.toml is refused");
        assert!(error.contains("pyproject.toml"), "{error}");
        assert!(
            !directory.exists(),
            "the engine folder must not be half-populated"
        );
    }
}

fn install_local_engine(spec: LocalEngineSpec) {
    let result = (|| -> Result<(), String> {
        let directory = local_engine_directory(spec)?;
        fs::create_dir_all(&directory)
            .map_err(|error| format!("the engine directory could not be created: {error}"))?;
        let log_path = directory.join("engine.log");
        let mut log = fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&log_path)
            .map_err(|error| format!("the install log could not be opened: {error}"))?;
        append_log(&mut log, "installing the local speech engine");
        // The source tree is what `uv sync` needs. Prefer `git` when the host
        // has it (keeps the shallow clone and its provenance), otherwise fetch
        // the GitHub source archive with `curl` and unpack it with `tar` — both
        // are in the Flatpak runtime and on a stock Linux host, so a machine
        // without `git` can still install the engine (2026-12-30 audit).
        if !directory.join("pyproject.toml").is_file() && !directory.join(".git").is_dir() {
            match find_program("git") {
                Some(git) => {
                    let arguments = vec![
                        "clone".to_owned(),
                        "--depth".to_owned(),
                        "1".to_owned(),
                        if spec.repository_ref.is_empty() {
                            String::new()
                        } else {
                            "--branch".to_owned()
                        },
                    ];
                    let mut arguments: Vec<String> = arguments
                        .into_iter()
                        .filter(|argument| !argument.is_empty())
                        .collect();
                    if !spec.repository_ref.is_empty() {
                        arguments.push(spec.repository_ref.to_owned());
                    }
                    arguments.push(spec.repository.to_owned());
                    arguments.push(".".to_owned());
                    run_engine_step(&git, &arguments, &directory, &mut log, "git clone")?;
                }
                None => {
                    fetch_engine_archive(spec, &directory, &mut log)?;
                }
            }
        }
        let uv = ensure_uv(&directory, &mut log)?;
        let arguments: Vec<String> = spec
            .install_args
            .iter()
            .map(|argument| (*argument).to_owned())
            .collect();
        if !arguments.is_empty() {
            run_engine_step(&uv, &arguments, &directory, &mut log, "uv sync")?;
        }
        append_log(&mut log, "installation finished");
        Ok(())
    })();
    let mut state = local_engine_manager().lock().unwrap();
    state.installing = false;
    state.install_engine = Some(spec.id.to_owned());
    state.install_error = result.err();
}

pub(crate) fn local_engine_install(request: &Request) -> Response {
    let Some(body) = request.json() else {
        return Response::error(
            400,
            "WEB_INVALID_BODY",
            r#"the body must be {"engine": "vieneu"}"#,
        );
    };
    let id = body
        .get("engine")
        .and_then(|value| value.as_str())
        .unwrap_or("vieneu");
    let Some(spec) = local_engine_spec(id) else {
        return Response::error(
            400,
            "LOCAL_ENGINE_UNKNOWN",
            "no local speech engine has that id",
        );
    };
    if !spec.installable {
        return Response::error(
            400,
            "LOCAL_ENGINE_NOT_INSTALLABLE",
            "this engine is started from a command and cannot be downloaded",
        );
    }
    if local_engine_installed(spec) {
        return local_engines();
    }
    {
        let mut state = local_engine_manager().lock().unwrap();
        if state.installing {
            return Response::error(
                409,
                "LOCAL_ENGINE_INSTALLING",
                "a local speech engine install is already running",
            );
        }
        state.installing = true;
        state.install_engine = Some(spec.id.to_owned());
        state.install_error = None;
    }
    thread::spawn(move || install_local_engine(spec));
    local_engines()
}

fn local_engine_id(body: &serde_json::Value) -> String {
    body.get("engine")
        .and_then(|value| value.as_str())
        .unwrap_or("vieneu")
        .to_owned()
}

pub(crate) fn local_engine_start(request: &Request) -> Response {
    let body = request.json().unwrap_or(serde_json::Value::Null);
    let id = local_engine_id(&body);
    let Some(spec) = local_engine_spec(&id) else {
        return Response::error(
            400,
            "LOCAL_ENGINE_UNKNOWN",
            "no local speech engine has that id",
        );
    };
    let command = body
        .get("command")
        .and_then(|value| value.as_str())
        .unwrap_or("")
        .trim()
        .to_owned();
    if spec.id == "custom" && command.is_empty() {
        return Response::error(
            400,
            "LOCAL_ENGINE_COMMAND_REQUIRED",
            "enter the command that starts this server",
        );
    }
    if spec.installable && !local_engine_installed(spec) {
        return Response::error(
            409,
            "LOCAL_ENGINE_NOT_INSTALLED",
            "download and install the engine before starting it",
        );
    }
    {
        let mut state = local_engine_manager().lock().unwrap();
        reap_engine_child(&mut state);
        if state.installing {
            return Response::error(
                409,
                "LOCAL_ENGINE_INSTALLING",
                "the local speech engine is still being installed",
            );
        }
        if state.child.is_some() {
            return Response::error(
                409,
                "LOCAL_ENGINE_ALREADY_RUNNING",
                "a local speech server started by this host is already running",
            );
        }
    }
    if local_engine_health() {
        return Response::error(
            409,
            "LOCAL_ENGINE_ALREADY_RUNNING",
            "a local speech server is already answering at 127.0.0.1:8000; stop it where it was started",
        );
    }
    let directory = match local_engine_directory(spec) {
        Ok(directory) => directory,
        Err(message) => {
            return Response::error(500, "LOCAL_ENGINE_DIRECTORY", &message);
        }
    };
    if let Err(error) = fs::create_dir_all(&directory) {
        return Response::error(
            500,
            "LOCAL_ENGINE_DIRECTORY",
            &format!("the engine directory could not be created: {error}"),
        );
    }
    let log_path = directory.join("engine.log");
    let mut log_file = match fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(&log_path)
    {
        Ok(file) => file,
        Err(error) => {
            return Response::error(
                500,
                "LOCAL_ENGINE_LOG",
                &format!("the engine log could not be opened: {error}"),
            );
        }
    };
    let (program, program_arguments) = if spec.id == "custom" {
        or_platform::host().shell_command(&command)
    } else {
        let uv = match ensure_uv(&directory, &mut log_file) {
            Ok(uv) => uv,
            Err(message) => {
                let mut state = local_engine_manager().lock().unwrap();
                state.error = Some(message.clone());
                return Response::error(503, "LOCAL_ENGINE_UV", &message);
            }
        };
        let arguments: Vec<String> = spec
            .start_args
            .iter()
            .map(|argument| (*argument).to_owned())
            .collect();
        (uv, arguments)
    };
    append_log(
        &mut log_file,
        &format!("$ {} {}", program.display(), program_arguments.join(" ")),
    );
    let stderr_file = match log_file.try_clone() {
        Ok(file) => file,
        Err(error) => {
            return Response::error(
                500,
                "LOCAL_ENGINE_LOG",
                &format!("the engine log could not be opened: {error}"),
            );
        }
    };
    let mut command = Command::new(&program);
    command.args(&program_arguments);
    command
        .current_dir(&directory)
        .stdin(Stdio::null())
        .stdout(Stdio::from(log_file))
        .stderr(Stdio::from(stderr_file))
        .env("PYTHONUNBUFFERED", "1");
    if spec.id == "vieneu" {
        command
            .env("VIENEU_BACKEND", "onnx")
            .env("VIENEU_DEVICE", "cpu")
            .env("VIENEU_PRECISION", "fp32")
            .env("HOST", "127.0.0.1")
            .env("PORT", "8000");
    }
    let child = match or_platform::host().spawn_child(&mut command) {
        Ok(child) => child,
        Err(error) => {
            let message = format!("the local speech server could not start: {error}");
            let mut state = local_engine_manager().lock().unwrap();
            state.error = Some(message.clone());
            return Response::error(503, "LOCAL_ENGINE_START", &message);
        }
    };
    {
        let mut state = local_engine_manager().lock().unwrap();
        state.child = Some(child);
        state.engine = spec.id.to_owned();
        state.error = None;
        state.group = false;
    }
    local_engines()
}

pub(crate) fn local_engine_stop(request: &Request) -> Response {
    let body = request.json().unwrap_or(serde_json::Value::Null);
    let id = local_engine_id(&body);
    let Some(spec) = local_engine_spec(&id) else {
        return Response::error(
            400,
            "LOCAL_ENGINE_UNKNOWN",
            "no local speech engine has that id",
        );
    };
    let mut child = {
        let mut state = local_engine_manager().lock().unwrap();
        reap_engine_child(&mut state);
        if state.child.is_none() || state.engine != spec.id {
            return Response::error(
                409,
                "LOCAL_ENGINE_NOT_OWNED",
                "no local speech server started by this host is running for that engine",
            );
        }
        state.child.take().unwrap()
    };
    let pid = child.id();
    // Ask politely first, then kill the whole process tree through the adapter
    // (Unix: process group; Windows: Job Object) so a local engine's Python
    // children never outlive the stop request.
    or_platform::host().terminate_process(pid);
    let deadline = Instant::now() + Duration::from_secs(4);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            _ if Instant::now() >= deadline => {
                or_platform::host().kill_process_tree(pid).ok();
                let _ = child.kill();
                let _ = child.wait();
                break;
            }
            _ => thread::sleep(Duration::from_millis(100)),
        }
    }
    {
        let mut state = local_engine_manager().lock().unwrap();
        state.error = None;
    }
    local_engines()
}

fn local_reference_content_type(filename: &str) -> &'static str {
    let extension = filename
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase())
        .unwrap_or_default();
    match extension.as_str() {
        "mp3" => "audio/mpeg",
        "flac" => "audio/flac",
        "ogg" => "audio/ogg",
        "m4a" => "audio/mp4",
        _ => "audio/wav",
    }
}

fn local_reference_filename(filename: &str) -> String {
    let leaf = filename
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("reference.wav")
        .trim();
    let safe: String = leaf
        .chars()
        .filter(|character| !character.is_control() && *character != '"')
        .collect();
    if safe.is_empty() {
        "reference.wav".to_owned()
    } else {
        safe
    }
}

fn stored_clone_root(engine: &str) -> Option<PathBuf> {
    let spec = local_engine_spec(engine)?;
    crate::assistant::app_support_root()
        .map(|root| root.join("tts").join("voice-clones").join(spec.id))
}

fn stored_clone_key(engine: &str, id: &str) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in engine
        .as_bytes()
        .iter()
        .copied()
        .chain(core::iter::once(0u8))
        .chain(id.as_bytes().iter().copied())
    {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

struct StoredVoiceClone {
    id: String,
    name: String,
    filename: String,
    denoise: bool,
    clip: Vec<u8>,
}

fn store_voice_clone(
    engine: &str,
    id: &str,
    name: &str,
    filename: &str,
    denoise: bool,
    clip: &[u8],
) {
    let Some(root) = stored_clone_root(engine) else {
        return;
    };
    let directory = root.join(stored_clone_key(engine, id));
    if fs::create_dir_all(&directory).is_err() {
        return;
    }
    let metadata = serde_json::json!({
        "id": id,
        "name": name,
        "filename": filename,
        "denoise": denoise,
    });
    if fs::write(directory.join("reference.json"), metadata.to_string()).is_err() {
        return;
    }
    let _ = fs::write(directory.join("reference.bin"), clip);
}

fn stored_voice_clones(engine: &str) -> Vec<StoredVoiceClone> {
    let Some(root) = stored_clone_root(engine) else {
        return Vec::new();
    };
    let Ok(entries) = fs::read_dir(root) else {
        return Vec::new();
    };
    let mut clones = Vec::new();
    for entry in entries.flatten() {
        let directory = entry.path();
        let Ok(meta_bytes) = fs::read(directory.join("reference.json")) else {
            continue;
        };
        let Ok(metadata) = serde_json::from_slice::<serde_json::Value>(&meta_bytes) else {
            continue;
        };
        let id = metadata
            .get("id")
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty());
        let name = metadata
            .get("name")
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty());
        let filename = metadata
            .get("filename")
            .and_then(serde_json::Value::as_str)
            .map(local_reference_filename)
            .unwrap_or_else(|| "reference.wav".to_owned());
        let denoise = metadata
            .get("denoise")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(true);
        let (Some(id), Some(name)) = (id, name) else {
            continue;
        };
        let Ok(clip) = fs::read(directory.join("reference.bin")) else {
            continue;
        };
        if clip.is_empty() {
            continue;
        }
        clones.push(StoredVoiceClone {
            id: id.to_owned(),
            name: name.to_owned(),
            filename,
            denoise,
            clip,
        });
    }
    clones
}

fn restore_stored_voice_clones(engine: &str, voices: &mut [LocalVoice]) -> bool {
    let mut added = false;
    for stored in stored_voice_clones(engine) {
        if voices
            .iter()
            .any(|voice| voice.id == stored.id || voice.name == stored.name)
        {
            continue;
        }
        if local_voice_enroll_post(&stored.name, &stored.filename, stored.denoise, &stored.clip)
            .is_ok()
        {
            added = true;
        }
    }
    added
}

fn local_voice_enroll_post(
    name: &str,
    filename: &str,
    denoise: bool,
    clip: &[u8],
) -> Result<String, String> {
    let content_type = local_reference_content_type(filename);
    const BOUNDARY: &str = "or-host-speech-enrollment-boundary";
    let mut body = Vec::new();
    body.extend_from_slice(
        format!("--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"name\"\r\n\r\n{name}\r\n")
            .as_bytes(),
    );
    body.extend_from_slice(
        format!(
            "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"denoise\"\r\n\r\n{}\r\n",
            if denoise { "true" } else { "false" }
        )
        .as_bytes(),
    );
    body.extend_from_slice(
        format!(
            "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\nContent-Type: {content_type}\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(clip);
    body.extend_from_slice(format!("\r\n--{BOUNDARY}--\r\n").as_bytes());
    let multipart = format!("multipart/form-data; boundary={BOUNDARY}");
    let response = local_request(
        "POST",
        "/v1/voices",
        &[("Content-Type", &multipart), ("Accept", "application/json")],
        &body,
        SPEECH_TIMEOUT,
    )?;
    if response.status < 200 || response.status >= 300 {
        return Err(format!(
            "The local speech server could not enrol the voice: {}",
            local_error_message(&response)
        ));
    }
    let value: serde_json::Value =
        serde_json::from_slice(&response.body).unwrap_or(serde_json::Value::Null);
    let id = value
        .get("id")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .unwrap_or(name);
    Ok(id.to_owned())
}

pub(crate) fn local_voice_enroll(
    engine: &str,
    name: &str,
    filename: &str,
    denoise: bool,
    clip: &[u8],
) -> Response {
    if local_engine_spec(engine).is_none() {
        return Response::error(
            400,
            "LOCAL_ENGINE_UNKNOWN",
            "no local speech engine has that id",
        );
    }
    let name = name.trim();
    if name.is_empty() || name.chars().any(char::is_control) {
        return Response::error(
            400,
            "LOCAL_VOICE_NAME",
            "the cloned voice needs a plain name without control characters",
        );
    }
    if clip.is_empty() {
        return Response::error(
            400,
            "LOCAL_REFERENCE_MISSING",
            "a reference clip is required",
        );
    }
    let filename = local_reference_filename(filename);
    let id = match local_voice_enroll_post(name, &filename, denoise, clip) {
        Ok(id) => id,
        Err(message) => return Response::error(503, "LOCAL_TTS_ENROLL", &message),
    };
    store_voice_clone(engine, &id, name, &filename, denoise, clip);
    Response::json(
        200,
        serde_json::json!({ "id": id, "name": name })
            .to_string()
            .into_bytes(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn streaming_wav(data_bytes: usize) -> Vec<u8> {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&u32::MAX.to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&48_000u32.to_le_bytes());
        bytes.extend_from_slice(&96_000u32.to_le_bytes());
        bytes.extend_from_slice(&2u16.to_le_bytes());
        bytes.extend_from_slice(&16u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&u32::MAX.to_le_bytes());
        bytes.resize(bytes.len() + data_bytes, 0);
        bytes
    }

    #[test]
    fn streaming_wav_sizes_are_measured_from_the_bytes_present() {
        let bytes = streaming_wav(96_000);
        assert_eq!(wav_duration_ms_bytes(&bytes).unwrap(), 1_000);
        let normalized = normalize_wav_header(bytes).unwrap();
        assert_eq!(
            u32::from_le_bytes(normalized[4..8].try_into().unwrap()),
            normalized.len() as u32 - 8
        );
        assert_eq!(
            u32::from_le_bytes(normalized[40..44].try_into().unwrap()),
            96_000
        );
        assert_eq!(wav_duration_ms_bytes(&normalized).unwrap(), 1_000);
    }

    #[test]
    fn a_concrete_data_size_is_preserved() {
        let mut bytes = streaming_wav(96_000);
        bytes[4..8].copy_from_slice(&96_036u32.to_le_bytes());
        bytes[40..44].copy_from_slice(&96_000u32.to_le_bytes());
        let normalized = normalize_wav_header(bytes).unwrap();
        assert_eq!(
            u32::from_le_bytes(normalized[40..44].try_into().unwrap()),
            96_000
        );
    }

    #[test]
    fn a_reference_file_keeps_a_safe_leaf_and_real_type() {
        assert_eq!(local_reference_content_type("voice.mp3"), "audio/mpeg");
        assert_eq!(local_reference_content_type("voice.unknown"), "audio/wav");
        assert_eq!(local_reference_filename("../../voice.flac"), "voice.flac");
        assert_eq!(local_reference_filename("bad\nname.wav"), "badname.wav");
    }

    #[test]
    fn the_engine_catalog_and_request_engine_id_are_stable() {
        let vieneu = local_engine_spec("vieneu").expect("the default engine exists");
        assert!(vieneu.installable);
        assert!(local_engine_spec("custom").is_some());
        assert!(local_engine_spec("missing").is_none());
        assert_eq!(
            local_engine_id(&serde_json::json!({"engine": "custom"})),
            "custom"
        );
        assert_eq!(local_engine_id(&serde_json::json!({})), "vieneu");
    }

    #[test]
    fn say_voice_listing_parses_names_with_spaces_and_locales() {
        let listing = "\nSamantha                en_US    # Most people recognize me by my voice.\n\
Siri Female             vi_VN    # Vietnamese\n\
Eddy (English (UK))     en-GB    # no comment\n\
bad line without locale\n";
        let voices = parse_say_voices(listing);
        assert!(
            voices.contains(&("Samantha".to_owned(), "en_US".to_owned())),
            "{voices:?}"
        );
        assert!(
            voices.contains(&("Siri Female".to_owned(), "vi_VN".to_owned())),
            "{voices:?}"
        );
        assert!(
            voices.contains(&("Eddy (English (UK))".to_owned(), "en_GB".to_owned())),
            "{voices:?}"
        );
    }

    #[test]
    fn the_system_voice_is_say_on_macos_and_espeak_elsewhere() {
        let is_macos = or_platform::host().identity().os == or_platform::OsFamily::MacOs;
        let voice = system_voice_program();
        if is_macos {
            let voice = voice.expect("macOS always ships /usr/bin/say");
            assert!(matches!(voice, SystemVoice::Say(_)), "{voice:?}");
            assert!(system_voice_unavailable_message().contains("say"));
        } else if let Some(voice) = voice {
            assert!(matches!(voice, SystemVoice::Espeak(_)), "{voice:?}");
        }
    }

    #[test]
    fn the_macos_say_engine_writes_a_48khz_pcm_wav() {
        if or_platform::host().identity().os != or_platform::OsFamily::MacOs {
            return;
        }
        let Some(voice) = system_voice_program() else {
            return;
        };
        let scratch = or_scratch::Scratch::new("or-web-say");
        let output = scratch.join("say.wav");
        speak(&voice, "en-us", 180, "hello from the test", &output).expect("say writes a WAV");
        let bytes = std::fs::read(&output).expect("the WAV exists");
        assert!(bytes.starts_with(b"RIFF"));
        let duration = wav_duration_ms_bytes(&bytes).expect("a readable WAV header");
        assert!(duration > 0, "duration {duration}");
        // --data-format=LEI16@48000: `say` writes a JUNK chunk before `fmt `,
        // so locate the fmt chunk rather than assuming a fixed offset.
        let fmt = bytes
            .windows(4)
            .position(|window| window == b"fmt ")
            .expect("a fmt chunk");
        let sample_rate = u32::from_le_bytes(bytes[fmt + 12..fmt + 16].try_into().unwrap());
        assert_eq!(sample_rate, 48_000);
    }

    #[test]
    fn a_local_voice_keeps_its_provider_prefix() {
        let voice = LocalVoice {
            id: "Ngọc Huyền".to_owned(),
            name: "Ngọc Huyền".to_owned(),
        };
        assert_eq!(local_voice_name(&voice), "Local · Ngọc Huyền");
    }

    #[test]
    fn a_github_repository_has_a_source_archive_url_for_the_installed_ref() {
        let vieneu = local_engine_spec("vieneu").unwrap();
        assert_eq!(
            repository_archive_url(vieneu.repository, vieneu.repository_ref).as_deref(),
            Some("https://github.com/pnnbao97/VieNeu-TTS/archive/refs/heads/main.tar.gz")
        );
        assert_eq!(
            repository_archive_url(vieneu.repository, "").as_deref(),
            Some("https://github.com/pnnbao97/VieNeu-TTS/archive/refs/heads/main.tar.gz")
        );
        assert_eq!(
            repository_archive_url("https://example.com/x/y", "main"),
            None
        );
        assert_eq!(repository_archive_url("", "main"), None);
    }

    #[test]
    fn an_engine_counts_as_installed_only_with_its_venv() {
        let scratch = or_scratch::Scratch::new("or-web-engine-installed");
        let directory = scratch.path().join("vieneu");
        assert!(!engine_directory_installed(&directory));
        fs::create_dir_all(&directory).unwrap();
        fs::write(directory.join("pyproject.toml"), b"[project]\n").unwrap();
        // Source without `.venv` is a half-installed clone whose `uv sync`
        // never finished; the install must still be offered.
        assert!(!engine_directory_installed(&directory));
        fs::create_dir_all(directory.join(".venv")).unwrap();
        assert!(engine_directory_installed(&directory));
    }

    #[test]
    fn a_legacy_engine_folder_is_moved_to_the_shared_support_root() {
        let scratch = or_scratch::Scratch::new("or-web-engine-migrate");
        let legacy = scratch.path().join("opencut-reinforced/tts/vieneu");
        let canonical = scratch.path().join("io.github.huou07.or_app/tts/vieneu");
        fs::create_dir_all(legacy.join(".venv")).unwrap();
        fs::write(legacy.join("pyproject.toml"), b"[project]\n").unwrap();
        adopt_legacy_engine(&legacy, &canonical);
        assert!(canonical.join("pyproject.toml").is_file());
        assert!(canonical.join(".venv").is_dir());
        assert!(!legacy.exists(), "moved, not duplicated");
        assert!(engine_directory_installed(&canonical));
        // A canonical folder that already exists is never overwritten by a
        // leftover legacy copy.
        let legacy_again = scratch.path().join("legacy2");
        fs::create_dir_all(&legacy_again).unwrap();
        fs::write(legacy_again.join("pyproject.toml"), b"old").unwrap();
        adopt_legacy_engine(&legacy_again, &canonical);
        assert_eq!(
            fs::read_to_string(canonical.join("pyproject.toml")).unwrap(),
            "[project]\n"
        );
        assert!(legacy_again.join("pyproject.toml").is_file());
    }

    #[test]
    fn uv_bootstrapped_into_home_local_bin_is_found_without_restart() {
        let scratch = or_scratch::Scratch::new("or-web-uv-lookup");
        let home = scratch.path().join("home");
        let local_bin = home.join(".local/bin");
        fs::create_dir_all(&local_bin).unwrap();
        let uv = local_bin.join("uv");
        fs::write(&uv, b"#!/bin/sh\n").unwrap();
        // `uv`'s installer puts the binary in `$HOME/.local/bin`; a PATH that
        // never gained that folder (the app was started before the bootstrap and
        // did not restart) still finds it through the home fallback.
        assert_eq!(
            find_program_in(
                "uv",
                Some(std::ffi::OsStr::new("/usr/bin:/bin")),
                Some(&home)
            ),
            Some(uv.clone())
        );
        // And the same answer after a bootstrap that only wrote the file: the
        // lookup reads the filesystem each time, so no restart is needed.
        assert_eq!(
            find_program_in("uv", Some(std::ffi::OsStr::new("")), Some(&home)),
            Some(uv)
        );
    }

    #[test]
    fn a_program_on_path_wins_over_the_home_fallback() {
        let scratch = or_scratch::Scratch::new("or-web-uv-path-wins");
        let home = scratch.path().join("home");
        let bin = scratch.path().join("bin");
        fs::create_dir_all(home.join(".local/bin")).unwrap();
        fs::create_dir_all(&bin).unwrap();
        fs::write(home.join(".local/bin/uv"), b"home").unwrap();
        fs::write(bin.join("uv"), b"path").unwrap();
        let path = bin.as_os_str();
        assert_eq!(
            find_program_in("uv", Some(path), Some(&home)),
            Some(bin.join("uv"))
        );
        // Nothing on PATH and nothing in the home folders → nothing found.
        assert_eq!(
            find_program_in(
                "uv",
                Some(std::ffi::OsStr::new("")),
                Some(&scratch.path().join("empty"))
            ),
            None
        );
    }

    #[test]
    fn sapi_voice_lines_parse_and_empty_list_is_reported() {
        let parsed = parse_sapi_voices(
            "Microsoft Zira Desktop\ten-US\tFemale\r\nMicrosoft David Desktop\ten-US\tMale\r\n",
        );
        assert_eq!(
            parsed,
            vec![
                ("Microsoft Zira Desktop".to_owned(), "en_US".to_owned()),
                ("Microsoft David Desktop".to_owned(), "en_US".to_owned()),
            ]
        );
        assert!(parse_sapi_voices("").is_empty());
        assert!(parse_sapi_voices("\r\n---\r\n").is_empty());
        // A gapped/reduced Windows image with zero voices.
        assert_eq!(sapi_rate_from_wpm(175), 0);
        assert_eq!(sapi_rate_from_wpm(90), -7);
        assert_eq!(sapi_rate_from_wpm(400), 10);
    }

    #[test]
    fn the_sapi_script_reads_utf8_stdin_and_writes_48khz_wav() {
        assert!(SAPI_SPEAK_SCRIPT.contains("InputEncoding"));
        assert!(SAPI_SPEAK_SCRIPT.contains("ReadToEnd"));
        assert!(SAPI_SPEAK_SCRIPT.contains("48000"));
        assert!(SAPI_SPEAK_SCRIPT.contains("OR_SAPI_VOICE"));
        assert!(SAPI_SPEAK_SCRIPT.contains("OR_SAPI_OUTPUT"));
        assert!(!SAPI_SPEAK_SCRIPT.contains("Speak(\""));
    }
}
