//! The HTTP/1.1 subset this server speaks, written against `std`.
//!
//! The workspace has no async runtime and does not want one: the OR core is
//! blocking, a project lock is held for the length of one request, and the web
//! surface is one client on a laptop or a VPN link. A thread per connection over
//! `std::net::TcpListener` is therefore the honest shape — the same choice
//! `or_ipc` already made for its socket server — and it keeps this crate free of
//! `tokio`, `hyper` and their transitive weight.

use std::collections::HashMap;
use std::fmt;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::sync::Arc;

/// The largest request line and header block this server accepts.
pub const MAX_HEAD_BYTES: usize = 64 * 1024;
/// The largest JSON body this server accepts on any route but an upload.
pub const MAX_BODY_BYTES: usize = 8 * 1024 * 1024;
/// The largest upload this server accepts, streamed to disk.
///
/// An upload is the one body that is a media file rather than a message: it is
/// written straight to its destination, so the bound is a disk bound rather than
/// a memory one.
pub const MAX_UPLOAD_BYTES: u64 = 8 * 1024 * 1024 * 1024;
/// How long a socket may take to produce a complete request head.
pub const READ_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);
/// The read/write window used for file bytes.
pub const WRITE_CHUNK: usize = 64 * 1024;

/// One parsed request: the method, the path, the query, the headers and the body.
#[derive(Debug)]
pub struct Request {
    pub method: String,
    pub path: String,
    pub query: HashMap<String, String>,
    headers: HashMap<String, String>,
    pub body: Vec<u8>,
}

impl Request {
    /// The value of one header, case-insensitively.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .get(&name.to_ascii_lowercase())
            .map(String::as_str)
    }

    /// One query parameter, decoded.
    pub fn param(&self, name: &str) -> Option<&str> {
        self.query.get(name).map(String::as_str)
    }

    /// The body as JSON, or `None` when it is empty or not JSON.
    pub fn json(&self) -> Option<serde_json::Value> {
        serde_json::from_slice(&self.body).ok()
    }
}

/// Why a request could not be read.
#[derive(Debug)]
pub enum RequestError {
    /// The peer closed before sending anything.
    Closed,
    /// The request head exceeded [`MAX_HEAD_BYTES`] or was malformed.
    Malformed(&'static str),
    /// The declared body exceeded [`MAX_BODY_BYTES`].
    BodyTooLarge,
    Io(std::io::Error),
}

impl fmt::Display for RequestError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Closed => formatter.write_str("the peer closed the connection"),
            Self::Malformed(reason) => write!(formatter, "malformed request: {reason}"),
            Self::BodyTooLarge => formatter.write_str("the request body is too large"),
            Self::Io(error) => write!(formatter, "could not read the request: {error}"),
        }
    }
}

impl From<std::io::Error> for RequestError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

/// A parsed request head, before its body is read.
///
/// Split from the body so one route can stream its body to a file. An uploaded
/// video is larger than any JSON this server accepts, and reading it into memory
/// only to write it out again would cost twice the file's size for nothing.
#[derive(Debug)]
pub struct Head {
    pub method: String,
    pub path: String,
    pub query: HashMap<String, String>,
    pub headers: HashMap<String, String>,
    pub content_length: u64,
    /// Whether the client permits another request on this connection after this one.
    pub keep_alive: bool,
}

impl Head {
    /// One query parameter, decoded.
    pub fn param(&self, name: &str) -> Option<&str> {
        self.query.get(name).map(String::as_str)
    }

    /// The request this head describes, with the body that was read for it.
    pub fn into_request(self, body: Vec<u8>) -> Request {
        Request {
            method: self.method,
            path: self.path,
            query: self.query,
            headers: self.headers,
            body,
        }
    }
}

/// Reads one request head from a connection.
pub fn read_head(stream: &mut BufReader<TcpStream>) -> Result<Head, RequestError> {
    let mut line = String::new();
    let read = stream.read_line(&mut line)?;
    if read == 0 {
        return Err(RequestError::Closed);
    }
    let mut parts = line.trim_end_matches(['\r', '\n']).split(' ');
    let method = parts
        .next()
        .ok_or(RequestError::Malformed("no method"))?
        .to_owned();
    let target = parts
        .next()
        .ok_or(RequestError::Malformed("no target"))?
        .to_owned();
    let version = parts.next().ok_or(RequestError::Malformed("no version"))?;
    if !version.starts_with("HTTP/1.") {
        return Err(RequestError::Malformed("unsupported version"));
    }

    let mut headers = HashMap::new();
    let mut head_bytes = line.len();
    loop {
        let mut header = String::new();
        let read = stream.read_line(&mut header)?;
        if read == 0 {
            return Err(RequestError::Malformed("truncated headers"));
        }
        head_bytes += read;
        if head_bytes > MAX_HEAD_BYTES {
            return Err(RequestError::Malformed("headers too large"));
        }
        let header = header.trim_end_matches(['\r', '\n']);
        if header.is_empty() {
            break;
        }
        let Some((name, value)) = header.split_once(':') else {
            return Err(RequestError::Malformed("header without a colon"));
        };
        headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_owned());
    }

    let content_length = headers
        .get("content-length")
        .map(|value| value.parse::<u64>())
        .transpose()
        .map_err(|_| RequestError::Malformed("invalid content-length"))?
        .unwrap_or(0);
    let keep_alive = match version {
        "HTTP/1.1" => !headers
            .get("connection")
            .is_some_and(|value| value.eq_ignore_ascii_case("close")),
        _ => headers
            .get("connection")
            .is_some_and(|value| value.eq_ignore_ascii_case("keep-alive")),
    };
    let (path, query) = split_target(&target);
    Ok(Head {
        method,
        path,
        query,
        headers,
        content_length,
        keep_alive,
    })
}

/// Reads the declared body of a request that is not an upload.
pub fn read_body(stream: &mut BufReader<TcpStream>, head: &Head) -> Result<Vec<u8>, RequestError> {
    if head.content_length > MAX_BODY_BYTES as u64 {
        return Err(RequestError::BodyTooLarge);
    }
    let mut body = vec![0; head.content_length as usize];
    if !body.is_empty() {
        stream.read_exact(&mut body)?;
    }
    Ok(body)
}

/// Streams a request body to `destination`, answering how many bytes were copied.
///
/// Uploads take this path rather than `read_body`: the size a media file can have
/// is not the size a JSON message can have, and a page that imported a 2 GB clip
/// should not make this server hold 2 GB of it.
pub fn copy_body_to(
    stream: &mut BufReader<TcpStream>,
    head: &Head,
    destination: &mut dyn Write,
) -> Result<u64, RequestError> {
    if head.content_length > MAX_UPLOAD_BYTES {
        return Err(RequestError::BodyTooLarge);
    }
    let mut remaining = head.content_length;
    let mut buffer = vec![0; WRITE_CHUNK];
    let mut copied = 0;
    while remaining > 0 {
        let want = (remaining.min(buffer.len() as u64)) as usize;
        stream.read_exact(&mut buffer[..want])?;
        destination.write_all(&buffer[..want])?;
        remaining -= want as u64;
        copied += want as u64;
    }
    destination.flush()?;
    Ok(copied)
}

/// Reads one request from a connection, leaving the stream open for the next.
pub fn read_request(stream: &mut BufReader<TcpStream>) -> Result<Request, RequestError> {
    let head = read_head(stream)?;
    let body = read_body(stream, &head)?;
    Ok(head.into_request(body))
}

/// Splits a request target into its path and its decoded query parameters.
fn split_target(target: &str) -> (String, HashMap<String, String>) {
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let mut params = HashMap::new();
    for pair in query.split('&').filter(|pair| !pair.is_empty()) {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        params.insert(percent_decode(name), percent_decode(value));
    }
    (percent_decode(path), params)
}

/// Encodes a URL component for query parameters and links.
pub fn percent_encode(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.as_bytes() {
        let keep = byte.is_ascii_alphanumeric() || matches!(*byte, b'-' | b'_' | b'.' | b'~');
        if keep {
            encoded.push(*byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

/// Decodes the percent escapes and `+` of a URL component.
pub fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'%' if index + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[index + 1..index + 3]).ok();
                match hex.and_then(|hex| u8::from_str_radix(hex, 16).ok()) {
                    Some(byte) => {
                        decoded.push(byte);
                        index += 3;
                    }
                    None => {
                        decoded.push(bytes[index]);
                        index += 1;
                    }
                }
            }
            b'+' => {
                decoded.push(b' ');
                index += 1;
            }
            byte => {
                decoded.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

/// A response this server can write.
pub enum Response {
    /// A body with its content type.
    Body {
        status: u16,
        content_type: &'static str,
        body: Vec<u8>,
    },
    /// A body plus headers the route owns (range replies, for one).
    WithHeaders {
        status: u16,
        content_type: &'static str,
        headers: Vec<(&'static str, String)>,
        body: Vec<u8>,
    },
    /// A shared body written without copying it out of its cache.
    Shared {
        status: u16,
        content_type: &'static str,
        headers: Vec<(&'static str, String)>,
        body: Arc<Vec<u8>>,
    },
    /// A shared body slice for a byte-range reply, written without copying.
    SharedRange {
        status: u16,
        content_type: &'static str,
        headers: Vec<(&'static str, String)>,
        body: Arc<Vec<u8>>,
        offset: usize,
        length: usize,
    },
    /// A held-open event stream.
    Stream {
        status: u16,
        content_type: &'static str,
        body: Box<dyn Write + Send>,
    },
    /// A response body streamed from a reader with a known length.
    Reader {
        status: u16,
        content_type: &'static str,
        headers: Vec<(&'static str, String)>,
        length: u64,
        body: Box<dyn Read + Send>,
    },
}

impl Response {
    /// JSON with a status.
    pub fn json(status: u16, body: Vec<u8>) -> Self {
        Self::Body {
            status,
            content_type: "application/json; charset=utf-8",
            body,
        }
    }

    /// A WAV programme window for a browser's own audio sink.
    pub fn wav(body: Vec<u8>) -> Self {
        Self::Body {
            status: 200,
            content_type: "audio/wav",
            body,
        }
    }

    /// A JSON error body carrying the core's stable code, never a sentence only.
    pub fn error(status: u16, code: &str, message: &str) -> Self {
        let body = serde_json::json!({ "code": code, "message": message });
        Self::json(status, body.to_string().into_bytes())
    }

    /// The status line's reason phrase.
    fn reason(status: u16) -> &'static str {
        match status {
            200 => "OK",
            204 => "No Content",
            206 => "Partial Content",
            304 => "Not Modified",
            400 => "Bad Request",
            404 => "Not Found",
            405 => "Method Not Allowed",
            409 => "Conflict",
            416 => "Range Not Satisfiable",
            500 => "Internal Server Error",
            503 => "Service Unavailable",
            _ => "Unknown",
        }
    }
}

/**
 * Writes one response, then flushes.
 *
 * Every reply declares its length. `close` asks the peer to close the socket
 * after this reply; a persistent HTTP/1.1 connection is answered with
 * `keep-alive` so a page polling preview state at 16-30 ms reuses the socket
 * instead of opening a connection and a server thread per read.
 */
pub fn write_response(
    stream: &mut TcpStream,
    response: Response,
    close: bool,
) -> std::io::Result<()> {
    match response {
        Response::Body {
            status,
            content_type,
            body,
        } => write_head_and_body(stream, status, content_type, &[], &body, close),
        Response::WithHeaders {
            status,
            content_type,
            headers,
            body,
        } => write_head_and_body(stream, status, content_type, &headers, &body, close),
        Response::Shared {
            status,
            content_type,
            headers,
            body,
        } => write_head_and_body(
            stream,
            status,
            content_type,
            &headers,
            body.as_slice(),
            close,
        ),
        Response::SharedRange {
            status,
            content_type,
            headers,
            body,
            offset,
            length,
        } => {
            let end = offset.saturating_add(length).min(body.len());
            let slice = body.get(offset.min(body.len())..end).unwrap_or(&[]);
            write_head_and_body(stream, status, content_type, &headers, slice, close)
        }
        Response::Stream {
            status,
            content_type,
            mut body,
        } => {
            let head = format!(
                "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
                status,
                Response::reason(status),
                content_type
            );
            stream.write_all(head.as_bytes())?;
            stream.flush()?;
            body.flush()?;
            Ok(())
        }
        Response::Reader {
            status,
            content_type,
            headers,
            length,
            mut body,
        } => {
            let connection = if close { "close" } else { "keep-alive" };
            let head = response_head(status, content_type, &headers, Some(length), connection);
            stream.write_all(&head)?;
            std::io::copy(&mut body, stream)?;
            stream.flush()
        }
    }
}

/// Builds one response head in memory, so a socket never receives the header as
/// a dozen independent `write` calls. On a persistent connection those small
/// writes interact with Nagle and delayed ACK and cost ~40 ms per read; one
/// buffer also saves the syscalls.
fn response_head(
    status: u16,
    content_type: &str,
    headers: &[(&'static str, String)],
    content_length: Option<u64>,
    connection: &str,
) -> Vec<u8> {
    // A route that has its own caching rule states it; everything else is a live
    // answer about a project and must not be reused.
    let cache_control = headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("Cache-Control"))
        .map(|(_, value)| value.as_str())
        .unwrap_or("no-store");
    let mut head = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\n",
        status,
        Response::reason(status),
        content_type
    );
    if let Some(length) = content_length {
        head.push_str(&format!("Content-Length: {length}\r\n"));
    }
    head.push_str(&format!(
        "Connection: {connection}\r\nCache-Control: {cache_control}\r\n"
    ));
    for (name, value) in headers {
        if name.eq_ignore_ascii_case("Cache-Control") {
            continue;
        }
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("\r\n");
    head.into_bytes()
}

fn write_head_and_body(
    stream: &mut TcpStream,
    status: u16,
    content_type: &str,
    headers: &[(&'static str, String)],
    body: &[u8],
    close: bool,
) -> std::io::Result<()> {
    let connection = if close { "close" } else { "keep-alive" };
    let mut response = response_head(
        status,
        content_type,
        headers,
        Some(body.len() as u64),
        connection,
    );
    response.extend_from_slice(body);
    stream.write_all(&response)?;
    stream.flush()
}

/// One byte range of a file, resolved against its length.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ByteRange {
    pub start: u64,
    pub end: u64,
}

impl ByteRange {
    /// The number of bytes in the range, saturated end included.
    pub fn len(self) -> u64 {
        self.end - self.start + 1
    }
}

/// Why a `Range` header could not be honoured.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RangeError {
    /// The header names a range this server does not support (multiple ranges).
    Unsupported,
    /// The header is syntactically wrong.
    Malformed,
    /// The range starts at or after the end of the file.
    Unsatisfiable,
}

/**
 * Parses a single `bytes=` range against a known length.
 *
 * Both the `start-end` and the `start-` forms are supported, plus the suffix
 * form `-N`, which is what a browser sends when it seeks to a position it can
 * only describe from the end. Multiple ranges are refused rather than silently
 * answered with the first: a `multipart/byteranges` reply this server does not
 * write would be a wrong answer, and the client's retry without the header is a
 * correct one.
 */
pub fn parse_range(header: &str, length: u64) -> Result<ByteRange, RangeError> {
    let Some(spec) = header.trim().strip_prefix("bytes=") else {
        return Err(RangeError::Malformed);
    };
    let spec = spec.trim();
    if spec.contains(',') {
        return Err(RangeError::Unsupported);
    }
    let Some((start, end)) = spec.split_once('-') else {
        return Err(RangeError::Malformed);
    };
    if length == 0 {
        return Err(RangeError::Unsatisfiable);
    }
    if start.is_empty() {
        // A suffix range: the last N bytes.
        let wanted = end.parse::<u64>().map_err(|_| RangeError::Malformed)?;
        if wanted == 0 {
            return Err(RangeError::Unsatisfiable);
        }
        let start = length.saturating_sub(wanted);
        return Ok(ByteRange {
            start,
            end: length - 1,
        });
    }
    let start = start.parse::<u64>().map_err(|_| RangeError::Malformed)?;
    if start >= length {
        return Err(RangeError::Unsatisfiable);
    }
    let end = if end.is_empty() {
        length - 1
    } else {
        end.parse::<u64>()
            .map_err(|_| RangeError::Malformed)?
            .min(length - 1)
    };
    if end < start {
        return Err(RangeError::Malformed);
    }
    Ok(ByteRange { start, end })
}

/// The content type for a file name, by extension.
pub fn content_type_for(name: &str) -> &'static str {
    let extension = name
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase())
        .unwrap_or_default();
    match extension.as_str() {
        "html" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "json" => "application/json; charset=utf-8",
        "webmanifest" => "application/manifest+json; charset=utf-8",
        "txt" => "text/plain; charset=utf-8",
        "ico" => "image/x-icon",
        "wasm" => "application/wasm",
        "mjs" => "text/javascript; charset=utf-8",
        "map" | "symbols" => "text/plain; charset=utf-8",
        "otf" => "font/otf",
        "ttf" => "font/ttf",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "mp4" | "m4v" => "video/mp4",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        "mkv" => "video/x-matroska",
        "mp3" => "audio/mpeg",
        "m4a" | "aac" => "audio/mp4",
        "wav" => "audio/wav",
        "flac" => "audio/flac",
        "tif" | "tiff" => "image/tiff",
        "exr" => "image/x-exr",
        "ogg" | "opus" => "audio/ogg",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::{
        ByteRange, RangeError, content_type_for, parse_range, percent_decode, split_target,
    };

    #[test]
    fn a_closed_range_is_honoured_exactly() {
        assert_eq!(
            parse_range("bytes=10-19", 100),
            Ok(ByteRange { start: 10, end: 19 })
        );
    }

    #[test]
    fn an_open_range_reads_to_the_end() {
        assert_eq!(
            parse_range("bytes=90-", 100),
            Ok(ByteRange { start: 90, end: 99 })
        );
    }

    #[test]
    fn a_range_past_the_end_is_clamped() {
        assert_eq!(
            parse_range("bytes=90-500", 100),
            Ok(ByteRange { start: 90, end: 99 })
        );
    }

    #[test]
    fn a_suffix_range_counts_back_from_the_end() {
        assert_eq!(
            parse_range("bytes=-10", 100),
            Ok(ByteRange { start: 90, end: 99 })
        );
        assert_eq!(
            parse_range("bytes=-500", 100),
            Ok(ByteRange { start: 0, end: 99 })
        );
    }

    #[test]
    fn a_range_starting_at_the_end_is_unsatisfiable() {
        assert_eq!(
            parse_range("bytes=100-", 100),
            Err(RangeError::Unsatisfiable)
        );
        assert_eq!(parse_range("bytes=-0", 100), Err(RangeError::Unsatisfiable));
        assert_eq!(parse_range("bytes=0-", 0), Err(RangeError::Unsatisfiable));
    }

    #[test]
    fn a_backwards_range_is_malformed() {
        assert_eq!(parse_range("bytes=20-10", 100), Err(RangeError::Malformed));
    }

    #[test]
    fn multiple_ranges_are_refused_rather_than_truncated() {
        assert_eq!(
            parse_range("bytes=0-9,20-29", 100),
            Err(RangeError::Unsupported)
        );
    }

    #[test]
    fn a_header_without_the_bytes_unit_is_malformed() {
        assert_eq!(parse_range("items=0-9", 100), Err(RangeError::Malformed));
    }

    #[test]
    fn a_target_splits_into_path_and_decoded_query() {
        let (path, query) = split_target("/api/media/a%20b/stream?offset=1&t=n%2Fd");
        assert_eq!(path, "/api/media/a b/stream");
        assert_eq!(query.get("offset").map(String::as_str), Some("1"));
        assert_eq!(query.get("t").map(String::as_str), Some("n/d"));
    }

    #[test]
    fn percent_decoding_keeps_what_it_cannot_decode() {
        assert_eq!(percent_decode("a%2Fb"), "a/b");
        assert_eq!(percent_decode("100%"), "100%");
    }

    #[test]
    fn content_types_follow_the_file_name() {
        assert_eq!(content_type_for("clip.mp4"), "video/mp4");
        assert_eq!(content_type_for("CLIP.MOV"), "video/quicktime");
        assert_eq!(content_type_for("unknown.bin"), "application/octet-stream");
        assert_eq!(content_type_for("noext"), "application/octet-stream");
    }
}
