use crate::live_host::{LiveProjectHostState, ProjectHostEventKind, shared_host_state};
use crate::protocol::{
    ApplicationSuccess, CheckpointResponse, DescribeResponse, EndpointDescriptor,
    IpcCommandDescriptor, IpcErrorCode, IpcProtocolError, IpcQueryDescriptor, IpcRequest,
    IpcResponse, IpcResponseResult, IpcSuccess, IpcTransport, MAX_DESCRIPTOR_BYTES,
    OR_LOCAL_IPC_PROTOCOL_VERSION, ResolvedSaveResponse, SalvageResponse, SaveResponse, is_uuid_v4,
    read_frame, write_frame,
};
use or_core::{
    ApplicationRequest, ApplicationResponse, MotionMaterializeResponse, ProjectFileSession,
    ProjectFileSessionErrorCode, command_catalog, query_catalog,
};
use serde::Deserialize;
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
};
use uuid::Uuid;

/// How long the handshake frame may take before the connection is dropped.
///
/// A real client sends its frame immediately; this deadline exists so a local
/// process that connects and says nothing cannot hold a worker forever. It is a
/// handshake deadline, not an operation deadline: the read timeout is cleared
/// once the request is in hand, so a render that takes a minute is unaffected.
///
/// Both transports enforce it. The Unix socket sets it on the socket; a Windows
/// named pipe cannot carry a read timeout, so its stream polls the pipe and
/// gives up at this deadline instead (see `windows::PipeStream`).
pub(crate) const HANDSHAKE_READ_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

/// How long a dead-endpoint sweep waits on one socket before deciding the endpoint is
/// ALIVE. Short on purpose: the sweep runs on the START path, and a busy listener whose
/// accept loop has not caught up looks identical to a wedged one from here.
///
/// UNIX ONLY because only the Unix sweep connects: on Windows the endpoint is a named pipe
/// and the sweep decides by DIRECTORY AGE, so nothing reads this. `#[cfg]` rather than an
/// allow, because an unused constant on Windows is a claim about code that is not compiled
/// there — and clippy treats it as an error in this repository.
#[cfg(unix)]
const SWEEP_CONNECT_TIMEOUT: std::time::Duration = std::time::Duration::from_millis(200);

/// How long a runtime directory with no socket at all is left alone, because it is
/// most likely a server that has made its directory and not yet bound its socket.
///
/// `create_runtime_directory` runs BEFORE `UnixListener::bind`, so between those two
/// statements the directory exists and nothing is listening. The sweep treated that
/// as a dead server: measured 2026-12-08, `attached_captions_cli_...` answered
/// `binding local IPC socket (50 path bytes; TMPDIR 0; system temp 4): No such file
/// or directory (os error 2)` while other lanes started servers in parallel — the
/// sweep had removed the directory out from under the bind. The socket-present case
/// needs no grace: a socket that exists and does not answer is a dead server, and it
/// is exactly what the sweep is for.
///
/// UNIX ONLY, for the same reason as `SWEEP_CONNECT_TIMEOUT` above: only the Unix sweep
/// can tell "no socket yet" from "socket that refuses", so on Windows nothing reads this
/// and clippy reports it as dead code. The Windows sweeper states its own hour directly,
/// because there a named pipe leaves no file whose absence could mean "about to bind".
#[cfg(unix)]
const SWEEP_EMPTY_DIRECTORY_GRACE: std::time::Duration = std::time::Duration::from_secs(60);

/// How long a response write may take. A client that stops reading would
/// otherwise block the worker on a full socket buffer.
///
/// A socket write deadline; a Windows named pipe has no equivalent, because
/// `WriteFile` on a blocking pipe is bounded by the pipe's own buffer and the
/// client either reads or disconnects.
#[cfg(unix)]
const HANDSHAKE_WRITE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

/// Most connections served at once.
///
/// The server is one process on one machine, used by the app and a CLI. A cap
/// keeps a local process that opens sockets in a loop from turning into unbounded
/// threads; work beyond it is dropped rather than queued, so a caller retries
/// instead of waiting behind a flood.
pub(crate) const MAX_CONCURRENT_CONNECTIONS: usize = 64;

/// A counting semaphore for worker permits.
///
/// Shared with the workers by `Arc` so a permit can outlive the accept loop's
/// stack frame: the permit belongs to the thread it was issued to.
pub(crate) struct ConnectionBudget {
    live: std::sync::Mutex<usize>,
    limit: usize,
}

/// One held permit. Dropping it returns the permit, including on a panic in the
/// worker, which is what keeps the cap from leaking slots.
pub(crate) struct ConnectionPermit {
    budget: Arc<ConnectionBudget>,
}

impl ConnectionBudget {
    pub(crate) fn new(limit: usize) -> Self {
        Self {
            live: std::sync::Mutex::new(0),
            limit,
        }
    }

    /// A permit when there is room. A poisoned lock reports no room rather than
    /// panicking: refusing new work is the safe answer for a poisoned budget.
    pub(crate) fn try_enter(self: &Arc<Self>) -> Option<ConnectionPermit> {
        let mut live = self.live.lock().ok()?;
        if *live >= self.limit {
            return None;
        }
        *live += 1;
        Some(ConnectionPermit {
            budget: Arc::clone(self),
        })
    }
}

impl Drop for ConnectionPermit {
    fn drop(&mut self) {
        if let Ok(mut live) = self.budget.live.lock()
            && *live > 0
        {
            *live -= 1;
        }
    }
}

/// One live local IPC host for one file-backed project session.
pub struct LocalIpcServer {
    descriptor: EndpointDescriptor,
    descriptor_path: PathBuf,
    stopping: Arc<AtomicBool>,
    worker: Option<JoinHandle<Result<(), IpcProtocolError>>>,
}

impl LocalIpcServer {
    /// Binds the platform-local transport and writes a new private descriptor.
    pub fn start(
        session: ProjectFileSession,
        descriptor_path: Option<&Path>,
    ) -> Result<Self, IpcProtocolError> {
        Self::start_shared(
            shared_host_state(session, None, None, None),
            descriptor_path,
        )
    }

    /// Starts IPC with the runtimes a real host attaches.
    ///
    /// Export and motion materialisation are HANDLERS, not protocol, so a host
    /// started without them answers `EXPORT_RUNTIME_UNAVAILABLE` — which is what a
    /// headless `or session serve` did before this existed, meaning an agent over
    /// IPC could edit a project and could not deliver it. The same handlers the app
    /// attaches are passed here, so there is one export pipeline rather than a
    /// second one grown inside the CLI.
    pub fn start_with_handlers(
        session: ProjectFileSession,
        descriptor_path: Option<&Path>,
        export_handler: Option<Arc<dyn crate::ExportRequestHandler>>,
        motion_handler: Option<Arc<dyn crate::MotionMaterializeHandler>>,
    ) -> Result<Self, IpcProtocolError> {
        Self::start_shared(
            shared_host_state(session, export_handler, motion_handler, None),
            descriptor_path,
        )
    }

    pub(crate) fn start_shared(
        shared: Arc<Mutex<LiveProjectHostState>>,
        descriptor_path: Option<&Path>,
    ) -> Result<Self, IpcProtocolError> {
        let (project_id, project_instance_id) = {
            let state = shared.lock().map_err(|_| {
                IpcProtocolError::Io(std::io::Error::other("project host state is unavailable"))
            })?;
            (
                state.session.session().project_id(),
                state.session.session().project_instance_id(),
            )
        };
        let mut auth_token_uuid = Uuid::new_v4();
        while auth_token_uuid.to_string() == project_id.to_string()
            || auth_token_uuid.to_string() == project_instance_id.to_string()
        {
            auth_token_uuid = Uuid::new_v4();
        }
        let auth_token = auth_token_uuid.to_string();
        sweep_dead_runtime_directories();
        let runtime_dir = create_runtime_directory()?;
        let descriptor_path = descriptor_path
            .map(Path::to_path_buf)
            .unwrap_or_else(|| runtime_dir.join("endpoint.json"));
        let mut resources = EndpointResources {
            runtime_dir: Some(runtime_dir.clone()),
            descriptor_path: descriptor_path.clone(),
            descriptor_created: false,
            socket_path: None,
        };

        #[cfg(unix)]
        let (endpoint, bound) = {
            use std::os::unix::{ffi::OsStrExt, net::UnixListener};

            let socket_path = runtime_dir.join("s");
            let listener = UnixListener::bind(&socket_path).map_err(|error| {
                let tmpdir_bytes = std::env::var_os("TMPDIR")
                    .map(|path| path.as_os_str().as_bytes().len())
                    .unwrap_or(0);
                let system_temp_bytes = std::env::temp_dir().as_os_str().as_bytes().len();
                IpcProtocolError::Io(std::io::Error::new(
                    error.kind(),
                    format!(
                        "binding local IPC socket ({} path bytes; TMPDIR {tmpdir_bytes}; system temp {system_temp_bytes}): {error}",
                        socket_path.as_os_str().as_bytes().len(),
                    ),
                ))
            })?;
            resources.socket_path = Some(socket_path.clone());
            or_platform::host()
                .restrict_private_file(&socket_path)
                .map_err(IpcProtocolError::Io)?;
            let endpoint = socket_path
                .to_str()
                .ok_or(IpcProtocolError::UnsupportedPlatform)?
                .to_owned();
            (endpoint, BoundEndpoint::Unix(listener))
        };

        #[cfg(windows)]
        let (endpoint, bound) = {
            let pipe_name = format!(r"\\.\pipe\opencut-reinforced-{}", Uuid::new_v4());
            let pipe = crate::windows::create_server_pipe(&pipe_name)?;
            (
                pipe_name.clone(),
                BoundEndpoint::Windows { pipe, pipe_name },
            )
        };

        #[cfg(not(any(unix, windows)))]
        let (endpoint, bound): (String, BoundEndpoint) = {
            let _ = (runtime_dir, auth_token);
            return Err(IpcProtocolError::UnsupportedPlatform);
        };

        let descriptor = EndpointDescriptor::new(
            bound.transport(),
            endpoint,
            auth_token,
            project_id,
            project_instance_id,
        );
        write_descriptor(
            &descriptor_path,
            &descriptor,
            &mut resources.descriptor_created,
        )?;

        let stopping = Arc::new(AtomicBool::new(false));
        let worker_stopping = Arc::clone(&stopping);
        let worker_token = descriptor.auth_token().to_owned();
        let worker = thread::Builder::new()
            .name("or-local-ipc".to_owned())
            .spawn(move || {
                let result = serve(bound, shared, worker_token, worker_stopping);
                drop(resources);
                result
            })
            .map_err(IpcProtocolError::Io)?;

        Ok(Self {
            descriptor,
            descriptor_path,
            stopping,
            worker: Some(worker),
        })
    }

    pub fn descriptor(&self) -> &EndpointDescriptor {
        &self.descriptor
    }

    pub fn descriptor_path(&self) -> &Path {
        &self.descriptor_path
    }

    /// Waits until an authenticated shutdown request ends the server loop.
    pub fn wait(mut self) -> Result<(), IpcProtocolError> {
        self.join_worker()
    }

    fn join_worker(&mut self) -> Result<(), IpcProtocolError> {
        let Some(worker) = self.worker.take() else {
            return Ok(());
        };
        worker.join().map_err(|_| {
            IpcProtocolError::Io(std::io::Error::other("local IPC server thread panicked"))
        })?
    }
}

impl Drop for LocalIpcServer {
    fn drop(&mut self) {
        if self.worker.is_none() {
            return;
        }
        self.stopping.store(true, Ordering::SeqCst);
        wake_server(&self.descriptor);
        let _ = self.join_worker();
    }
}

struct EndpointResources {
    runtime_dir: Option<PathBuf>,
    descriptor_path: PathBuf,
    descriptor_created: bool,
    socket_path: Option<PathBuf>,
}

impl Drop for EndpointResources {
    fn drop(&mut self) {
        if self.descriptor_created {
            let _ = fs::remove_file(&self.descriptor_path);
        }
        if let Some(path) = &self.socket_path {
            let _ = fs::remove_file(path);
        }
        if let Some(path) = &self.runtime_dir {
            let _ = fs::remove_dir(path);
        }
    }
}

#[cfg(unix)]
enum BoundEndpoint {
    Unix(std::os::unix::net::UnixListener),
}

#[cfg(windows)]
enum BoundEndpoint {
    Windows {
        pipe: crate::windows::PipeHandle,
        pipe_name: String,
    },
}

#[cfg(not(any(unix, windows)))]
enum BoundEndpoint {}

impl BoundEndpoint {
    fn transport(&self) -> IpcTransport {
        #[cfg(unix)]
        {
            let _ = self;
            IpcTransport::UnixDomainSocket
        }
        #[cfg(windows)]
        {
            let _ = self;
            IpcTransport::WindowsNamedPipe
        }
        #[cfg(not(any(unix, windows)))]
        match *self {}
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RequestEnvelope {
    protocol_version: u32,
    request_id: Uuid,
    auth_token: String,
    request: IpcRequest,
}

/// Removes the runtime directories of servers that are no longer running.
///
/// The guard that owns a live server's directory removes it in `Drop`, which covers a clean
/// `session shutdown` and covers a panic. It does NOT cover `SIGTERM`, `SIGKILL` or a host
/// that powered off: the process is gone and `Drop` never ran, so `<tmp>/or-ipc-<uuid>` and
/// the descriptor beside it stay forever. Measured on this host: a `kill -TERM` on
/// `or session serve` left both, and every later `--attach` answered only "local IPC endpoint
/// is unavailable" — a sentence that does not say the app it names is gone.
///
/// So a server sweeps at START rather than trying to run code at its own death. A directory
/// is stale when its socket cannot be CONNECTED to: a live server's socket accepts, and a
/// dead one refuses. Connecting does not disturb the server, because the connection is
/// dropped without writing a frame.
///
/// Bounded on purpose: only entries named `or-ipc-<uuid>` in the temp directory are
/// considered, an entry that is not a directory is skipped, and a failure to remove one is
/// ignored — a sweep that could itself abort a start would be worse than the litter.
/// Whether an `or-ipc-<uuid>` directory still answers.
///
/// Split out of the sweep so the property that matters can be proven without a live
/// server: a socket nobody is accepting on must NOT block the caller forever.
#[cfg(unix)]
fn endpoint_still_answers(socket: &std::path::Path) -> bool {
    use std::os::unix::net::UnixStream;
    // `std::os::unix::net::UnixStream` has no `connect_timeout`, so the connect is
    // delegated to a thread we are willing to abandon: a thread parked in `connect`
    // forever costs a detached stack, while a START blocked on one costs the product.
    let (probe_tx, probe_rx) = std::sync::mpsc::channel();
    let probe_path = socket.to_path_buf();
    std::thread::spawn(move || {
        let connected = match UnixStream::connect(&probe_path) {
            Ok(stream) => {
                drop(stream);
                true
            }
            Err(error) => error.kind() == std::io::ErrorKind::PermissionDenied,
        };
        let _ = probe_tx.send(connected);
    });
    // No answer in time means the endpoint may be alive with a full backlog, so the sweep
    // keeps it rather than deleting a session's directory on a guess.
    probe_rx.recv_timeout(SWEEP_CONNECT_TIMEOUT).unwrap_or(true)
}

/// Whether the directory was touched more recently than `grace`.
///
/// An unreadable modification time answers `true`: a directory whose age cannot be
/// established is kept, because the alternative is deleting a live session's runtime
/// directory on a failed `stat`.
fn younger_than(path: &std::path::Path, grace: std::time::Duration) -> bool {
    path.metadata()
        .and_then(|meta| meta.modified())
        .map(|modified| modified.elapsed().map(|age| age < grace).unwrap_or(true))
        .unwrap_or(true)
}

fn runtime_temp_dir() -> PathBuf {
    or_platform::host()
        .paths()
        .runtime_temp_dir
        .unwrap_or_else(std::env::temp_dir)
}

fn sweep_dead_runtime_directories() {
    let Ok(entries) = fs::read_dir(runtime_temp_dir()) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        let Some(id) = name.strip_prefix("or-ipc-") else {
            continue;
        };
        if Uuid::parse_str(id).is_err() || !path.is_dir() {
            continue;
        }
        let socket = path.join("s");
        // On Windows the endpoint is a named pipe, not a file in this directory, so a
        // directory here is checked by its age rather than by connecting.
        #[cfg(not(unix))]
        let alive = {
            let _ = &socket;
            younger_than(&path, std::time::Duration::from_secs(60 * 60))
        };
        #[cfg(unix)]
        let alive = if socket.exists() {
            // A real socket that refuses a connection is only dead when the
            // directory is past the grace window: a server mid-restart (or a
            // sibling test that has just bound and is about to accept) has a
            // socket that can refuse for a moment, and deleting its directory
            // then fails a live session. A plain file named `s` (a stale
            // leftover, never a socket) is dead at once.
            use std::os::unix::fs::FileTypeExt;
            let is_socket = socket
                .symlink_metadata()
                .map(|metadata| metadata.file_type().is_socket())
                .unwrap_or(false);
            endpoint_still_answers(&socket)
                || (is_socket && younger_than(&path, SWEEP_EMPTY_DIRECTORY_GRACE))
        } else {
            // No socket at all: a server that has made its directory and not yet
            // bound, or one that died in between. Only the second is collectable,
            // and only once the grace has passed — see
            // SWEEP_EMPTY_DIRECTORY_GRACE for the measurement that made this
            // necessary.
            younger_than(&path, SWEEP_EMPTY_DIRECTORY_GRACE)
        };
        if !alive {
            let _ = fs::remove_dir_all(&path);
        }
    }
}

#[cfg(unix)]
fn create_runtime_directory() -> Result<PathBuf, IpcProtocolError> {
    let id = Uuid::new_v4();
    // The adapter names the base (macOS: the per-user `TMPDIR`, on a short
    // Darwin `sun_path`; Linux: the `/tmp` baseline). The socket path must sit
    // below `sockaddr_un.sun_path` (104 bytes incl. NUL), so a long temp base
    // shortens the per-endpoint directory name instead of failing at bind.
    let base = socket_runtime_base();
    let path = short_runtime_directory(base.as_path(), &id.simple().to_string());
    or_platform::host()
        .create_private_dir(&path)
        .map_err(IpcProtocolError::Io)?;
    Ok(path)
}

/// The base a Unix-socket runtime directory is created under.
#[cfg(unix)]
fn socket_runtime_base() -> PathBuf {
    or_platform::host()
        .socket_runtime_base()
        .unwrap_or_else(|| std::env::temp_dir())
}

/// A per-endpoint directory whose `s` socket stays below Darwin's 104-byte
/// `sun_path` bound.
///
/// Linux's `/tmp/or-ipc-<uuid>` already fits, so it keeps that name; macOS's
/// `/var/folders/.../T` is long enough that the suffix is trimmed from 32 hex
/// characters down to 8 before the path fits. If even the 8-character form
/// cannot fit (a deeply nested `TMPDIR`), the untrimmed `or-ipc-<uuid>` name is
/// returned and `bind` reports the length; nothing is truncated silently.
#[cfg(unix)]
fn short_runtime_directory(base: &Path, suffix: &str) -> PathBuf {
    use std::os::unix::ffi::OsStrExt;

    let standard = base.join(format!("or-ipc-{suffix}"));
    if standard.join("s").as_os_str().as_bytes().len() < 104 {
        return standard;
    }
    let mut suffix_len = suffix.len().min(32);
    while suffix_len >= 8 {
        let candidate = base.join(format!("o{}", &suffix[..suffix_len]));
        if candidate.join("s").as_os_str().as_bytes().len() < 104 {
            return candidate;
        }
        suffix_len -= 1;
    }
    standard
}

#[cfg(windows)]
fn create_runtime_directory() -> Result<PathBuf, IpcProtocolError> {
    let id = Uuid::new_v4();
    let path = runtime_temp_dir().join(format!("or-ipc-{id}"));
    crate::windows::create_private_directory(&path).map_err(IpcProtocolError::Io)?;
    Ok(path)
}

#[cfg(not(any(unix, windows)))]
fn create_runtime_directory() -> Result<PathBuf, IpcProtocolError> {
    Err(IpcProtocolError::UnsupportedPlatform)
}

fn write_descriptor(
    path: &Path,
    descriptor: &EndpointDescriptor,
    created: &mut bool,
) -> Result<(), IpcProtocolError> {
    let encoded =
        serde_json::to_vec_pretty(descriptor).map_err(|_| IpcProtocolError::InvalidDescriptor)?;
    if encoded.len() as u64 > MAX_DESCRIPTOR_BYTES {
        return Err(IpcProtocolError::InvalidDescriptor);
    }
    #[cfg(windows)]
    let mut file = crate::windows::create_private_file(path).map_err(IpcProtocolError::Io)?;
    #[cfg(not(windows))]
    let mut file = or_platform::host()
        .open_private_file(path, or_platform::PrivateFileMode::CreateNew)
        .map_err(IpcProtocolError::Io)?;
    *created = true;
    file.write_all(&encoded).map_err(IpcProtocolError::Io)?;
    file.sync_all().map_err(IpcProtocolError::Io)
}

#[cfg(unix)]
fn serve(
    bound: BoundEndpoint,
    shared: Arc<Mutex<LiveProjectHostState>>,
    auth_token: String,
    stopping: Arc<AtomicBool>,
) -> Result<(), IpcProtocolError> {
    let BoundEndpoint::Unix(listener) = bound;
    // A blocking `accept` sleeps until a client arrives instead of waking twice
    // a millisecond to ask the same question. `stop` and a shutdown request wake
    // it by connecting to the endpoint, so the loop still leaves promptly.
    let wake_socket = listener
        .local_addr()
        .ok()
        .and_then(|address| address.as_pathname().map(Path::to_path_buf));
    let connections = Arc::new(ConnectionBudget::new(MAX_CONCURRENT_CONNECTIONS));
    loop {
        if stopping.load(Ordering::SeqCst) {
            break;
        }
        let stream = match listener.accept() {
            Ok((stream, _)) => stream,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error) => {
                if stopping.load(Ordering::SeqCst) {
                    break;
                }
                return Err(IpcProtocolError::Io(error));
            }
        };
        // The wake connection exists only to end `accept`; it is not a request
        // and must not hold a worker waiting for a handshake that never comes.
        if stopping.load(Ordering::SeqCst) {
            drop(stream);
            break;
        }
        let prepared = stream
            .set_nonblocking(false)
            // A client that connects and then says nothing must not park a thread
            // forever: the read deadline is what makes "one thread per connection"
            // a bounded offer rather than an unbounded one. It is applied before the
            // handshake, because the unauthenticated frame is the cheap one to send
            // and therefore the one a hostile local process would withhold.
            .and_then(|()| stream.set_read_timeout(Some(HANDSHAKE_READ_TIMEOUT)))
            .and_then(|()| stream.set_write_timeout(Some(HANDSHAKE_WRITE_TIMEOUT)));
        if let Err(error) = prepared {
            // macOS returns EINVAL when the peer closed the connection before the
            // socket options are applied (a liveness probe does exactly that:
            // connect, then drop). One dead connection must not end the accept
            // loop and tear down every other client's endpoint; drop it and keep
            // draining. Any other error is still the loop's to report.
            if error.kind() == std::io::ErrorKind::InvalidInput {
                continue;
            }
            return Err(IpcProtocolError::Io(error));
        }
        // The read deadline covers the request frame only. A motion render takes
        // its time *after* the frame is in hand, and that work touches the
        // socket only when the response is written — under the write deadline
        // below. So no operation is cut short at 30 s; only a connection that
        // never speaks is.
        let Some(entered) = connections.try_enter() else {
            // At the cap, answer nothing and drop: a caller that retries gets
            // its work served on the next attempt, and the accept loop keeps
            // draining instead of growing without bound.
            continue;
        };
        // A motion render can take seconds. Serve each connection on its own
        // thread so a render never queues the preview, queries or edits behind
        // it; the project host state is still serialised by its own mutex.
        let shared = Arc::clone(&shared);
        let auth_token = auth_token.clone();
        let worker_stopping = Arc::clone(&stopping);
        let wake_socket = wake_socket.clone();
        thread::spawn(move || {
            let _permit = entered;
            let mut stream = stream;
            if let Ok(true) = handle_shared_connection(&mut stream, &shared, &auth_token) {
                worker_stopping.store(true, Ordering::SeqCst);
                if let Some(path) = wake_socket {
                    let _ = std::os::unix::net::UnixStream::connect(path);
                }
            }
        });
    }
    drop(listener);
    Ok(())
}

#[cfg(windows)]
fn serve(
    bound: BoundEndpoint,
    shared: Arc<Mutex<LiveProjectHostState>>,
    auth_token: String,
    stopping: Arc<AtomicBool>,
) -> Result<(), IpcProtocolError> {
    let BoundEndpoint::Windows { pipe, pipe_name } = bound;
    let worker_token = auth_token;
    let worker_stopping = Arc::clone(&stopping);
    crate::windows::serve(pipe, &pipe_name, &stopping, move |stream| {
        if worker_stopping.load(Ordering::SeqCst) {
            return Ok(true);
        }
        handle_shared_connection(stream, &shared, &worker_token)
    })
}

#[cfg(not(any(unix, windows)))]
fn serve(
    _bound: BoundEndpoint,
    _shared: Arc<Mutex<LiveProjectHostState>>,
    _auth_token: String,
    _stopping: Arc<AtomicBool>,
) -> Result<(), IpcProtocolError> {
    Err(IpcProtocolError::UnsupportedPlatform)
}

#[cfg(test)]
fn handle_connection(
    stream: &mut (impl Read + Write),
    session: &mut ProjectFileSession,
    auth_token: &str,
) -> Result<bool, IpcProtocolError> {
    handle_connection_with(stream, auth_token, |request| dispatch(session, request))
}

fn handle_shared_connection(
    stream: &mut (impl Read + Write),
    shared: &Arc<Mutex<LiveProjectHostState>>,
    auth_token: &str,
) -> Result<bool, IpcProtocolError> {
    handle_connection_with(stream, auth_token, |request| {
        dispatch_shared(shared, request)
    })
}

fn handle_connection_with(
    stream: &mut (impl Read + Write),
    auth_token: &str,
    mut dispatch_request: impl FnMut(IpcRequest) -> (IpcResponseResult, bool),
) -> Result<bool, IpcProtocolError> {
    let payload = read_frame(stream)?;
    // A frame that arrived but cannot be read is the caller's fault, and saying
    // so is the difference between "you sent bad JSON" and "the server died":
    // the client otherwise sees only end-of-stream and reports `InvalidFrame`.
    // The request id is echoed when the envelope is form enough to carry one, so
    // the caller can match the refusal to its own request.
    let request_text = match std::str::from_utf8(&payload) {
        Ok(text) => text,
        Err(_) => {
            respond_with_code(stream, Uuid::nil(), IpcErrorCode::InvalidFrame)?;
            return Ok(false);
        }
    };
    let envelope: RequestEnvelope = match serde_json::from_str(request_text) {
        Ok(envelope) => envelope,
        Err(_) => {
            let request_id = peek_request_id(request_text).unwrap_or_else(Uuid::nil);
            respond_with_code(stream, request_id, IpcErrorCode::InvalidRequest)?;
            return Ok(false);
        }
    };
    if !is_uuid_v4(envelope.request_id) {
        respond_with_code(stream, Uuid::nil(), IpcErrorCode::InvalidRequest)?;
        return Ok(false);
    }

    let (result, shutdown) = if envelope.protocol_version != OR_LOCAL_IPC_PROTOCOL_VERSION {
        (
            IpcResponseResult::Error(IpcErrorCode::UnsupportedProtocol),
            false,
        )
    } else if !token_matches(auth_token.as_bytes(), envelope.auth_token.as_bytes()) {
        (
            IpcResponseResult::Error(IpcErrorCode::AuthenticationFailed),
            false,
        )
    } else {
        dispatch_request(envelope.request)
    };

    let response = IpcResponse {
        protocol_version: OR_LOCAL_IPC_PROTOCOL_VERSION,
        request_id: envelope.request_id,
        result,
    };
    let encoded = serde_json::to_vec(&response).map_err(|_| IpcProtocolError::InvalidRequest)?;
    write_frame(stream, &encoded)?;
    Ok(shutdown)
}

/// Writes one refusal for a request that could not be dispatched, so the caller
/// reads a reason instead of a closed socket.
fn respond_with_code(
    stream: &mut impl Write,
    request_id: Uuid,
    code: IpcErrorCode,
) -> Result<(), IpcProtocolError> {
    let response = IpcResponse {
        protocol_version: OR_LOCAL_IPC_PROTOCOL_VERSION,
        request_id,
        result: IpcResponseResult::Error(code),
    };
    let encoded = serde_json::to_vec(&response).map_err(|_| IpcProtocolError::InvalidRequest)?;
    write_frame(stream, &encoded)
}

/// The request id from a malformed envelope, when the text names one.
///
/// A refused request is easier to act on when it can be matched to the call that
/// sent it, and `request_id` usually survives whatever made the rest unreadable.
fn peek_request_id(request_text: &str) -> Option<Uuid> {
    #[derive(Deserialize)]
    struct Partial {
        request_id: Uuid,
    }
    let partial: Partial = serde_json::from_str(request_text).ok()?;
    Some(partial.request_id).filter(|id| is_uuid_v4(*id))
}

fn dispatch(session: &mut ProjectFileSession, request: IpcRequest) -> (IpcResponseResult, bool) {
    match request {
        IpcRequest::Describe => (
            IpcResponseResult::Success(Box::new(IpcSuccess::Describe(describe(session)))),
            false,
        ),
        IpcRequest::Application(request) => {
            let response = session.handle_application_request(request);
            (dispatch_application_response(response), false)
        }
        IpcRequest::Save => match session.save() {
            Ok(()) => (
                IpcResponseResult::Success(Box::new(IpcSuccess::Save(SaveResponse {
                    project_revision: session.session().project_revision(),
                    dirty: session.is_dirty(),
                }))),
                false,
            ),
            Err(error) => (
                IpcResponseResult::Error(map_file_error(error.code())),
                false,
            ),
        },
        IpcRequest::Checkpoint => match session.autosave_checkpoint() {
            Ok(written) => (
                IpcResponseResult::Success(Box::new(IpcSuccess::Checkpoint(CheckpointResponse {
                    project_revision: session.session().project_revision(),
                    dirty: session.is_dirty(),
                    written,
                }))),
                false,
            ),
            Err(error) => (
                IpcResponseResult::Error(map_file_error(error.code())),
                false,
            ),
        },
        IpcRequest::Salvage { destination } => {
            let destination = std::path::PathBuf::from(destination);
            if !destination.is_absolute() {
                (
                    IpcResponseResult::Error(IpcErrorCode::InvalidRequest),
                    false,
                )
            } else {
                match session.salvage_to(&destination) {
                    Ok(()) => (
                        IpcResponseResult::Success(Box::new(IpcSuccess::Salvage(
                            SalvageResponse {
                                destination: destination.to_string_lossy().into_owned(),
                                project_revision: session.session().project_revision(),
                            },
                        ))),
                        false,
                    ),
                    Err(error) => {
                        let detail = error.to_string();
                        let code = if detail.contains("already exists") || detail.contains("Exists")
                        {
                            IpcErrorCode::DestinationExists
                        } else {
                            IpcErrorCode::StorageFailure
                        };
                        (IpcResponseResult::Error(code), false)
                    }
                }
            }
        }
        IpcRequest::ResolveSave { take_live } => {
            let outcome = if take_live {
                session.resolve_save_take_live()
            } else {
                session.resolve_save_take_disk()
            };
            match outcome {
                Ok(resolved) => (
                    IpcResponseResult::Success(Box::new(IpcSuccess::ResolveSave(
                        ResolvedSaveResponse {
                            project_revision: session.session().project_revision(),
                            live_revision: resolved.live_revision,
                            disk_revision: resolved.disk_revision,
                            live_copy: resolved.live_copy.to_string_lossy().into_owned(),
                            disk_copy: resolved
                                .disk_copy
                                .map(|path| path.to_string_lossy().into_owned()),
                            dirty: session.is_dirty(),
                        },
                    ))),
                    false,
                ),
                Err(error) => {
                    let detail = error.to_string();
                    let code = if detail.contains("already exists") || detail.contains("Exists") {
                        IpcErrorCode::DestinationExists
                    } else {
                        map_file_error(error.code())
                    };
                    (IpcResponseResult::Error(code), false)
                }
            }
        }
        IpcRequest::Shutdown { discard_unsaved } => {
            if session.is_dirty() && !discard_unsaved {
                (
                    IpcResponseResult::Error(IpcErrorCode::UnsavedChanges),
                    false,
                )
            } else {
                (
                    IpcResponseResult::Success(Box::new(IpcSuccess::Shutdown)),
                    true,
                )
            }
        }
    }
}

fn dispatch_shared(
    shared: &Arc<Mutex<LiveProjectHostState>>,
    request: IpcRequest,
) -> (IpcResponseResult, bool) {
    // A motion render can take seconds. Read its handler and identity, release
    // the host lock, render, then answer; preview and edits stay responsive.
    let request = match request {
        IpcRequest::Application(ApplicationRequest::MotionMaterialize(request)) => {
            let (handler, identity) = {
                let Ok(state) = shared.lock() else {
                    return (
                        IpcResponseResult::Error(IpcErrorCode::ServerStateError),
                        false,
                    );
                };
                if state.closing {
                    return (
                        IpcResponseResult::Error(IpcErrorCode::ServerStateError),
                        false,
                    );
                }
                (state.motion_handler(), state.project_identity())
            };
            let response = match handler {
                Some(handler) => handler.handle_motion_materialize_request(identity, request),
                None => MotionMaterializeResponse::failure(
                    "MOTION_RUNTIME_UNAVAILABLE",
                    "the project host has no motion materialisation runtime",
                ),
            };
            return (
                dispatch_application_response(ApplicationResponse::MotionMaterialize(response)),
                false,
            );
        }
        request => request,
    };
    let Ok(mut state) = shared.lock() else {
        return (
            IpcResponseResult::Error(IpcErrorCode::ServerStateError),
            false,
        );
    };
    if state.closing {
        return (
            IpcResponseResult::Error(IpcErrorCode::ServerStateError),
            false,
        );
    }

    let before = state.session.session().project_revision();
    let (result, shutdown) = match request {
        IpcRequest::Application(request) => (
            dispatch_application_response(state.handle_application_request(request)),
            false,
        ),
        request => dispatch(&mut state.session, request),
    };
    if state.session.session().project_revision() != before {
        state.publish(ProjectHostEventKind::ProjectChanged);
    }
    if matches!(
        &result,
        IpcResponseResult::Success(success) if matches!(success.as_ref(), IpcSuccess::Save(_))
    ) {
        state.publish(ProjectHostEventKind::ProjectSaved);
    }
    if shutdown {
        state.closing = true;
        state.publish(ProjectHostEventKind::SessionClosing);
    }
    (result, shutdown)
}

fn dispatch_application_response(response: ApplicationResponse) -> IpcResponseResult {
    match response {
        ApplicationResponse::Command(result) => IpcResponseResult::Success(Box::new(
            IpcSuccess::Application(ApplicationSuccess::Command(result)),
        )),
        ApplicationResponse::Query(result) => IpcResponseResult::Success(Box::new(
            IpcSuccess::Application(ApplicationSuccess::Query(result)),
        )),
        ApplicationResponse::Transaction(result) => IpcResponseResult::Success(Box::new(
            IpcSuccess::Application(ApplicationSuccess::Transaction(result)),
        )),
        ApplicationResponse::Export(result) => IpcResponseResult::Success(Box::new(
            IpcSuccess::Application(ApplicationSuccess::Export(result)),
        )),
        ApplicationResponse::MotionMaterialize(result) => IpcResponseResult::Success(Box::new(
            IpcSuccess::Application(ApplicationSuccess::MotionMaterialize(result)),
        )),
        ApplicationResponse::Transcription(result) => IpcResponseResult::Success(Box::new(
            IpcSuccess::Application(ApplicationSuccess::Transcription(result)),
        )),
        ApplicationResponse::Error(error) => IpcResponseResult::ApplicationError(error),
    }
}

fn describe(session: &mut ProjectFileSession) -> DescribeResponse {
    let status = session.status_snapshot();
    DescribeResponse {
        protocol_version: OR_LOCAL_IPC_PROTOCOL_VERSION,
        project_id: session.session().project_id(),
        project_instance_id: session.session().project_instance_id(),
        project_revision: session.session().project_revision(),
        dirty: session.is_dirty(),
        saved_revision: status.saved_revision,
        disk_revision: status.disk_revision,
        recovery_status: status.recovery_status,
        salvage_available: status.salvage_available,
        commands: command_catalog()
            .iter()
            .map(|descriptor| IpcCommandDescriptor {
                id: descriptor.id.to_owned(),
                schema_version: descriptor.schema_version,
                mutates_project: descriptor.mutates_project,
                allowed_in_transaction: descriptor.allowed_in_transaction,
            })
            .collect(),
        queries: query_catalog()
            .iter()
            .map(|descriptor| IpcQueryDescriptor {
                id: descriptor.id.to_owned(),
                schema_version: descriptor.schema_version,
            })
            .collect(),
    }
}

/// The code a caller can act on, not the state the server happens to be in.
///
/// Every one of these used to fold into `ServerStateError`, so a full disk, a
/// read-only directory and a destination that already existed all reached the
/// user as "the server is in an error state" — a sentence with no cause and no
/// next step. The mapping is one-to-one now.
fn map_file_error(code: ProjectFileSessionErrorCode) -> IpcErrorCode {
    match code {
        ProjectFileSessionErrorCode::RecoveryRequired => IpcErrorCode::RecoveryRequired,
        ProjectFileSessionErrorCode::ProjectFileChanged => IpcErrorCode::ProjectFileChanged,
        ProjectFileSessionErrorCode::SalvageRequired => IpcErrorCode::SalvageRequired,
        ProjectFileSessionErrorCode::DestinationExists => IpcErrorCode::DestinationExists,
        ProjectFileSessionErrorCode::DestinationBusy => IpcErrorCode::DestinationBusy,
        ProjectFileSessionErrorCode::StorageFailure => IpcErrorCode::StorageFailure,
    }
}

fn token_matches(expected: &[u8], provided: &[u8]) -> bool {
    let mut difference = expected.len() ^ provided.len();
    for index in 0..expected.len().max(provided.len()) {
        difference |= usize::from(
            expected.get(index).copied().unwrap_or(0) ^ provided.get(index).copied().unwrap_or(0),
        );
    }
    difference == 0
}

fn wake_server(descriptor: &EndpointDescriptor) {
    match descriptor.transport() {
        #[cfg(unix)]
        IpcTransport::UnixDomainSocket => {
            let _ = std::os::unix::net::UnixStream::connect(descriptor.endpoint());
        }
        #[cfg(windows)]
        IpcTransport::WindowsNamedPipe => crate::windows::wake(descriptor.endpoint()),
        #[allow(unreachable_patterns)]
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sweep's probe answers in bounded time, and says a listener is alive.
    ///
    /// `UnixStream::connect` has no timeout of its own: against a listener whose backlog is
    /// full it parks the caller, measured on this host as 200 connects that did not finish
    /// in two minutes while the same 200 with a 50 ms deadline took 0.8 ms. The sweep runs
    /// on the START path, so an unbounded connect there can delay every session.
    ///
    /// HONEST LIMIT: this lane does NOT reproduce the park. `UnixListener::bind` asks for
    /// the platform default backlog (128 on Linux), so a fixture cannot fill it with the
    /// handful of connections a test can hold open, and a sabotage raising the deadline to
    /// 60 s leaves this lane GREEN. What is proven is the bounded answer and the "alive"
    /// verdict for a listener; the hang itself is argued from the measurement above, not
    /// demonstrated here.
    ///
    /// Also NOT claimed: that this was the cause of CI's
    /// `a_motion_render_does_not_block_queries` timeout. That lane failed once, passes
    /// five consecutive runs here, and the sweep is one of several things on the START
    /// path; the bounded probe removes a way for START to stall without showing it did.
    #[cfg(unix)]
    #[test]
    fn a_socket_nobody_accepts_on_does_not_block_the_sweep() {
        use std::os::unix::net::UnixListener;
        let scratch = or_scratch::Scratch::new("ipc-sweep-probe");
        let socket = scratch.join("s");
        // Bound and never accepted on, with a backlog of one: the first connect fills it
        // and the SECOND is the one that parks, so the probe must be bounded either way.
        let listener = UnixListener::bind(&socket).expect("the socket binds");
        // Fill the backlog so a further connect would PARK rather than return. Measured
        // on this host with a backlog of one: the third connect parks, and every connect
        // after it parks too, which is the state the sweep must survive. Eight attempts
        // is comfortably past that even if a kernel rounds the backlog up.
        let mut parked = Vec::new();
        // `std::os::unix::net::UnixListener::bind` asks for the platform default backlog,
        // which on Linux is 128 — so a handful of connects does NOT saturate it, and a
        // fixture that tried to would be asserting a hang that cannot happen. What the
        // lane proves is the property the sweep NEEDS: the decision takes bounded time and
        // answers "alive" for a listener, whatever the kernel's state.
        for _ in 0..8 {
            if let Ok(stream) = std::os::unix::net::UnixStream::connect(&socket) {
                parked.push(stream);
            }
        }
        assert!(
            !parked.is_empty(),
            "the fixture needs at least one accepted connection to be a backlog test"
        );
        let started = std::time::Instant::now();
        let answered = super::endpoint_still_answers(&socket);
        let elapsed = started.elapsed();
        drop(parked);
        drop(listener);
        assert!(
            agreed_within(elapsed),
            "deciding whether {:?} answers took {elapsed:?}; the sweep runs on the START path",
            socket
        );
        assert!(
            answered,
            "a socket with a listener IS an endpoint, so the sweep must keep its directory"
        );
    }

    /// The probe answered inside its own deadline, with room for thread scheduling on a
    /// two-core runner.
    ///
    /// Unix only, with the helper it reads: on Windows neither the constant nor the probe
    /// exists, and a test-only function nothing calls is a warning this repository refuses.
    #[cfg(unix)]
    fn agreed_within(elapsed: std::time::Duration) -> bool {
        elapsed < super::SWEEP_CONNECT_TIMEOUT * 10
    }

    /// A server that dies without `Drop` leaves its directory; the next start collects it.
    ///
    /// `SIGTERM`, `SIGKILL` and a host that powered off all skip `Drop`, so a runtime
    /// directory outlives the process that owned it. Measured on this host: `kill -TERM` on
    /// `or session serve` left `<tmp>/or-ipc-<uuid>` and its descriptor, and every later
    /// `--attach` answered only "local IPC endpoint is unavailable". The sweep runs at START
    /// and removes a directory whose socket cannot be connected to.
    ///
    /// UNIX ONLY, and the reason is the sweep's own Windows rule: on Windows the endpoint is
    /// a named pipe rather than a file in this directory, so the sweep decides by AGE (a
    /// directory younger than an hour is kept). A lane cannot fabricate an old modification
    /// time without a platform call, and a directory it creates is always "young", so this
    /// lane would assert Unix behaviour on a platform that deliberately does not share it.
    /// The Windows rule is documented beside the sweep and is NOT covered by a lane.
    #[cfg(unix)]
    #[test]
    fn a_runtime_directory_whose_server_is_gone_is_collected_at_the_next_start() {
        // A directory shaped like a dead server's: the name the sweep looks for, a socket
        // path that does not answer, and no server behind it.
        // The name has to look exactly like a server's, so this one cannot be a `Scratch`
        // (which prefixes `or-scratch-`). It is removed in the happy path BY THE SWEEP, and
        // by a guard on the failing path -- the lane's own files must survive neither.
        let id = Uuid::new_v4();
        let dead = std::env::temp_dir().join(format!("or-ipc-{id}"));
        struct RemoveOnDrop(PathBuf);
        impl Drop for RemoveOnDrop {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let _dead_guard = RemoveOnDrop(dead.clone());
        fs::create_dir_all(&dead).expect("the stale directory is made");
        fs::write(dead.join("s"), b"not a socket").expect("the stale socket is written");
        fs::write(dead.join("endpoint.json"), b"{}").expect("the stale descriptor is written");

        // STARTING a server collects it — not calling the sweep by hand. A lane that calls
        // the helper proves the helper works; only a real start proves the SERVER sweeps,
        // and the difference is exactly the defect this lane exists for.
        // A GUARD, so a FAILING run cleans up too. An explicit remove placed after the
        // assertion leaks exactly when the lane is doing its job, because the panic skips
        // it — the first version of this lane left `or-ipc-sweep-<uuid>.orproj` behind,
        // which is the same defect the lane exists to catch, one level down.
        let project_home = or_scratch::Scratch::new("ipc-sweep");
        let path = project_home.join("project.orproj");
        save_project_file_atomic(&path, &ProjectDocument::new("A"))
            .expect("the project is written");
        let session = ProjectFileSession::open(&path).expect("the session opens");
        let server = LocalIpcServer::start_with_handlers(session, None, None, None)
            .expect("the server starts");

        assert!(
            !dead.exists(),
            "a directory whose server is gone is removed when a server starts"
        );
        drop(server);

        // A LIVE directory is left alone. This one holds a real listening socket.
        #[cfg(unix)]
        {
            use std::os::unix::net::UnixListener;
            let id = Uuid::new_v4();
            let live = std::env::temp_dir().join(format!("or-ipc-{id}"));
            let _live_guard = RemoveOnDrop(live.clone());
            fs::create_dir_all(&live).expect("the live directory is made");
            let _listener =
                UnixListener::bind(live.join("s")).expect("a listening socket is bound");

            let project_home = or_scratch::Scratch::new("ipc-live");
            let path = project_home.join("project.orproj");
            save_project_file_atomic(&path, &ProjectDocument::new("A"))
                .expect("the project is written");
            let session = ProjectFileSession::open(&path).expect("the session opens");
            let server = LocalIpcServer::start_with_handlers(session, None, None, None)
                .expect("the server starts");

            assert!(
                live.exists(),
                "a directory whose socket still accepts is left alone"
            );
            drop(server);
        }
    }
    /// A directory with no socket yet is a server starting, not a corpse.
    ///
    /// The race this lane pins, measured 2026-12-08: `create_runtime_directory` runs,
    /// the sweep of a SECOND server deletes the empty directory, and the first server's
    /// `UnixListener::bind` then answers `ENOENT`. In a test run of the workspace that
    /// surfaced as `attached_captions_cli_transcribes_reviews_and_imports_a_subtitle_file`
    /// failing with `binding local IPC socket (50 path bytes; TMPDIR 0; system temp 4):
    /// No such file or directory (os error 2)` — a lane unrelated to IPC, which is what
    /// makes the defect expensive to diagnose.
    #[cfg(unix)]
    #[test]
    fn an_empty_runtime_directory_that_may_be_starting_is_left_alone() {
        let id = Uuid::new_v4();
        let starting = std::env::temp_dir().join(format!("or-ipc-{id}"));
        struct RemoveOnDrop(PathBuf);
        impl Drop for RemoveOnDrop {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let _guard = RemoveOnDrop(starting.clone());
        // Shaped exactly like a server's directory between mkdir and bind: the name the
        // sweep looks for, and no `s` in it.
        fs::create_dir_all(&starting).expect("the starting directory is made");

        let project_home = or_scratch::Scratch::new("ipc-starting");
        let path = project_home.join("project.orproj");
        save_project_file_atomic(&path, &ProjectDocument::new("A"))
            .expect("the project is written");
        let session = ProjectFileSession::open(&path).expect("the session opens");
        let server = LocalIpcServer::start_with_handlers(session, None, None, None)
            .expect("the server starts");

        assert!(
            starting.exists(),
            "a directory with no socket is a server that may be about to bind, so the sweep keeps it"
        );
        drop(server);
    }

    /// The grace is a real duration, not a zero that would make the case above a fluke.
    #[cfg(unix)]
    #[test]
    fn the_empty_directory_grace_is_long_enough_for_a_bind() {
        assert!(super::SWEEP_EMPTY_DIRECTORY_GRACE >= std::time::Duration::from_secs(1));
    }

    use or_core::{ProjectDocument, save_project_file_atomic};
    use std::{
        fs,
        io::{Cursor, Read},
    };

    struct MemoryIo {
        input: Cursor<Vec<u8>>,
        output: Vec<u8>,
    }

    impl MemoryIo {
        fn new(input: Vec<u8>) -> Self {
            Self {
                input: Cursor::new(input),
                output: Vec::new(),
            }
        }
    }

    impl Read for MemoryIo {
        fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
            self.input.read(buffer)
        }
    }

    impl Write for MemoryIo {
        fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
            self.output.extend_from_slice(buffer);
            Ok(buffer.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// The one response `output` holds, decoded the way the client decodes it.
    fn decode_single_response(output: &[u8]) -> IpcResponse {
        let mut reader = MemoryIo::new(output.to_vec());
        let payload = read_frame(&mut reader).expect("a complete response frame");
        serde_json::from_slice(&payload).expect("a well-formed response")
    }

    fn fixture() -> (PathBuf, ProjectFileSession) {
        let directory = std::env::temp_dir().join(format!("or-ipc-server-test-{}", Uuid::new_v4()));
        fs::create_dir(&directory).unwrap();
        let path = directory.join("sample.orproj");
        save_project_file_atomic(&path, &ProjectDocument::new("A")).unwrap();
        let session = ProjectFileSession::open(&path).unwrap();
        (directory, session)
    }

    #[cfg(unix)]
    #[test]
    fn runtime_directory_uses_a_bindable_socket_path_on_linux_and_macos() {
        use std::os::unix::net::UnixListener;

        let base = socket_runtime_base();
        let runtime_dir = short_runtime_directory(&base, &Uuid::new_v4().simple().to_string());
        assert_eq!(runtime_dir.parent(), Some(base.as_path()));
        fs::create_dir(&runtime_dir).unwrap();

        let socket_path = runtime_dir.join("s");
        let bind_result = UnixListener::bind(&socket_path).map(drop);
        let cleanup_result = fs::remove_dir_all(&runtime_dir);
        bind_result.unwrap();
        cleanup_result.unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn runtime_directory_shortens_a_long_container_tmpdir_name_to_fit_socket_limit() {
        use std::os::unix::ffi::OsStrExt;
        use std::os::unix::net::UnixListener;

        let id = Uuid::new_v4();
        let container_tmp = Path::new("/tmp")
            .join(format!("or-ipc-container-{}", id.simple()))
            .join("x".repeat(32));
        fs::create_dir_all(&container_tmp).unwrap();
        let runtime_dir = short_runtime_directory(&container_tmp, &id.simple().to_string());
        assert_eq!(runtime_dir.parent(), Some(container_tmp.as_path()));
        assert!(runtime_dir.file_name().unwrap().to_str().unwrap().len() < 33);
        assert!(runtime_dir.join("s").as_os_str().as_bytes().len() < 104);
        fs::create_dir(&runtime_dir).unwrap();
        let bind = UnixListener::bind(runtime_dir.join("s")).map(drop);
        let cleanup = fs::remove_dir_all(&container_tmp);
        bind.unwrap();
        cleanup.unwrap();
    }

    fn framed_request(protocol_version: u32, auth_token: &str, request: IpcRequest) -> Vec<u8> {
        let value = serde_json::json!({
            "protocol_version": protocol_version,
            "request_id": Uuid::new_v4(),
            "auth_token": auth_token,
            "request": request,
        });
        let payload = serde_json::to_vec(&value).unwrap();
        let mut frame = (payload.len() as u32).to_be_bytes().to_vec();
        frame.extend(payload);
        frame
    }

    fn response(io: &MemoryIo) -> IpcResponse {
        let mut cursor = Cursor::new(io.output.as_slice());
        let payload = read_frame(&mut cursor).unwrap();
        serde_json::from_slice(&payload).unwrap()
    }

    #[test]
    fn the_connection_budget_refuses_past_its_limit_and_returns_dropped_permits() {
        // Both accept loops spend a permit per served connection, so the guard
        // itself has to be proven: the cap must refuse, and a dropped permit
        // must be reusable, or a busy host would leak its slots and stop
        // answering after enough connections.
        let budget = Arc::new(ConnectionBudget::new(2));
        let first = budget.try_enter().expect("the first permit is inside");
        let second = budget.try_enter().expect("the second permit is inside");
        assert!(
            budget.try_enter().is_none(),
            "a third call must be refused at the cap"
        );

        drop(first);
        let recycled = budget
            .try_enter()
            .expect("a dropped permit returns its slot");
        drop(recycled);
        drop(second);
        assert!(
            budget.try_enter().is_some(),
            "the budget is fully available again once every permit is dropped"
        );
    }

    #[test]
    fn the_default_cap_is_the_value_both_accept_loops_document() {
        assert_eq!(MAX_CONCURRENT_CONNECTIONS, 64);
    }

    #[test]
    fn authentication_and_protocol_rejections_happen_before_application_dispatch() {
        let (directory, mut session) = fixture();
        let original = session.session().project().clone();
        let token = Uuid::new_v4().to_string();
        let application_request = or_core::ApplicationRequest::Command(or_core::CommandEnvelope {
            command_id: "project.rename".to_owned(),
            schema_version: 1,
            project_id: session.session().project_id(),
            project_instance_id: session.session().project_instance_id(),
            expected_project_revision: session.session().project_revision(),
            arguments: serde_json::json!({ "name": "changed" }),
        });

        let mut bad_auth = MemoryIo::new(framed_request(
            OR_LOCAL_IPC_PROTOCOL_VERSION,
            "wrong-token",
            IpcRequest::Application(application_request),
        ));
        handle_connection(&mut bad_auth, &mut session, &token).unwrap();
        let bad_auth_response = response(&bad_auth);
        assert!(matches!(
            bad_auth_response.result,
            IpcResponseResult::Error(IpcErrorCode::AuthenticationFailed)
        ));
        let encoded_response = String::from_utf8(bad_auth.output[4..].to_vec()).unwrap();
        assert!(!encoded_response.contains(&original.id().to_string()));
        assert_eq!(session.session().project(), &original);

        let mut unsupported = MemoryIo::new(framed_request(
            OR_LOCAL_IPC_PROTOCOL_VERSION + 1,
            &token,
            IpcRequest::Application(or_core::ApplicationRequest::Command(
                or_core::CommandEnvelope {
                    command_id: "project.rename".to_owned(),
                    schema_version: 1,
                    project_id: session.session().project_id(),
                    project_instance_id: session.session().project_instance_id(),
                    expected_project_revision: session.session().project_revision(),
                    arguments: serde_json::json!({ "name": "changed" }),
                },
            )),
        ));
        handle_connection(&mut unsupported, &mut session, &token).unwrap();
        assert!(matches!(
            response(&unsupported).result,
            IpcResponseResult::Error(IpcErrorCode::UnsupportedProtocol)
        ));
        assert_eq!(session.session().project(), &original);
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn malformed_utf8_and_json_are_rejected_without_mutation() {
        let (directory, mut session) = fixture();
        let original = session.session().project().clone();

        // A complete frame whose bytes are not text, and one whose text is not
        // JSON: both are the caller's fault, and both used to close the socket
        // with no answer at all — which the client reports as a broken frame,
        // indistinguishable from a server that died. Each is now a readable
        // refusal that still mutates nothing.
        let mut invalid_utf8 = MemoryIo::new(vec![0, 0, 0, 1, 0xff]);
        assert!(matches!(
            handle_connection(&mut invalid_utf8, &mut session, "token"),
            Ok(false)
        ));
        assert_eq!(
            decode_single_response(&invalid_utf8.output).result,
            IpcResponseResult::Error(IpcErrorCode::InvalidFrame)
        );

        let mut invalid_json = MemoryIo::new(vec![0, 0, 0, 1, b'{']);
        assert!(matches!(
            handle_connection(&mut invalid_json, &mut session, "token"),
            Ok(false)
        ));
        let refusal = decode_single_response(&invalid_json.output);
        assert_eq!(
            refusal.result,
            IpcResponseResult::Error(IpcErrorCode::InvalidRequest)
        );
        assert_eq!(session.session().project(), &original);
        fs::remove_dir_all(directory).unwrap();
    }
}
