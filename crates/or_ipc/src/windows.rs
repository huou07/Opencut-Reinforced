use crate::protocol::{IpcProtocolError, MAX_IPC_FRAME_BYTES};
use std::{
    fs::File,
    io::{self, Read, Write},
    mem::size_of,
    os::windows::{ffi::OsStrExt, io::FromRawHandle},
    ptr::{null, null_mut},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{
        CloseHandle, ERROR_BROKEN_PIPE, ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, GENERIC_READ,
        GENERIC_WRITE, GetLastError, HANDLE, INVALID_HANDLE_VALUE, LocalFree,
    },
    Security::Authorization::{
        ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
    },
    Security::SECURITY_ATTRIBUTES,
    Storage::FileSystem::{
        CREATE_NEW, CreateDirectoryW, CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_GENERIC_WRITE,
        FlushFileBuffers, OPEN_EXISTING, PIPE_ACCESS_DUPLEX, READ_CONTROL, ReadFile, WriteFile,
    },
    System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE,
        PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT, PeekNamedPipe,
    },
};

const PIPE_BUFFER_BYTES: u32 = MAX_IPC_FRAME_BYTES as u32 + 4;
// A motion render can hold one instance for seconds, so the accept loop
// keeps spare instances for concurrent queries, edits and CLI clients.
const PIPE_INSTANCES: u32 = 8;
const OWNER_ONLY_DACL: &str = "D:P(A;;GA;;;OW)";
const OWNER_ONLY_DIRECTORY_DACL: &str = "D:P(A;OICI;GA;;;OW)";

struct PrivateSecurityAttributes {
    descriptor: *mut std::ffi::c_void,
    attributes: SECURITY_ATTRIBUTES,
}

impl PrivateSecurityAttributes {
    fn new(sddl: &str) -> io::Result<Self> {
        let sddl: Vec<u16> = sddl.encode_utf16().chain(Some(0)).collect();
        let mut descriptor = null_mut();
        // SAFETY: `sddl` is a NUL-terminated UTF-16 buffer that outlives the call,
        // `SDDL_REVISION_1` is the only revision the function accepts, `descriptor`
        // is a live out-parameter owned here, and the size out-parameter is
        // optional (passed null). On success the function hands over a
        // `LocalAlloc`-owned descriptor that `Drop` frees.
        if unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                sddl.as_ptr(),
                SDDL_REVISION_1,
                &mut descriptor,
                null_mut(),
            )
        } == 0
        {
            return Err(last_windows_error());
        }
        Ok(Self {
            descriptor,
            attributes: SECURITY_ATTRIBUTES {
                nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: descriptor,
                bInheritHandle: 0,
            },
        })
    }

    fn as_ptr(&self) -> *const SECURITY_ATTRIBUTES {
        &self.attributes
    }
}

impl Drop for PrivateSecurityAttributes {
    fn drop(&mut self) {
        if !self.descriptor.is_null() {
            // SAFETY: `descriptor` was returned by
            // `ConvertStringSecurityDescriptorToSecurityDescriptorW` and is freed
            // exactly once — `Drop` runs once and nulls nothing else into it.
            unsafe {
                LocalFree(self.descriptor);
            }
        }
    }
}

fn last_windows_error() -> io::Error {
    // SAFETY: `GetLastError` takes no arguments and only reads the calling
    // thread's last-error slot, which is always safe to read.
    io::Error::from_raw_os_error(unsafe { GetLastError() } as i32)
}

pub(crate) fn create_private_directory(path: &std::path::Path) -> io::Result<()> {
    let path: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let security = PrivateSecurityAttributes::new(OWNER_ONLY_DIRECTORY_DACL)?;
    // SAFETY: `path` is NUL-terminated UTF-16, and `security` owns the live
    // `SECURITY_ATTRIBUTES` and its descriptor until the call returns; both
    // outlive this statement.
    if unsafe { CreateDirectoryW(path.as_ptr(), security.as_ptr()) } == 0 {
        return Err(last_windows_error());
    }
    Ok(())
}

pub(crate) fn create_private_file(path: &std::path::Path) -> io::Result<File> {
    let path: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let security = PrivateSecurityAttributes::new(OWNER_ONLY_DACL)?;
    // SAFETY: `path` is NUL-terminated UTF-16, `security` outlives the call, the
    // template handle argument is optional (null), and `CREATE_NEW` means this
    // never truncates a file someone else owns. The returned handle is checked
    // against `INVALID_HANDLE_VALUE` before it is adopted by `File`.
    let handle = unsafe {
        CreateFileW(
            path.as_ptr(),
            FILE_GENERIC_WRITE | READ_CONTROL,
            0,
            security.as_ptr(),
            CREATE_NEW,
            FILE_ATTRIBUTE_NORMAL,
            null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return Err(last_windows_error());
    }
    // SAFETY: the handle is valid (checked above), uniquely owned by this
    // function, and never closed elsewhere — `File` takes sole ownership.
    Ok(unsafe { File::from_raw_handle(handle) })
}

pub(crate) struct PipeHandle {
    raw: HANDLE,
}

// SAFETY: Windows kernel handles are process-wide and have no thread affinity.
// This wrapper uniquely owns the handle, so moving it to the server worker is
// safe: no other value can close it, and no thread-only API is captured.
unsafe impl Send for PipeHandle {}

impl PipeHandle {
    fn new(raw: HANDLE) -> Self {
        Self { raw }
    }

    /// Drops the peer of a connected instance and leaves the handle usable for
    /// the next connection.
    ///
    /// The accept loop takes this path when every worker slot is busy: the Unix
    /// loop answers such a caller by closing its socket, and reusing the
    /// instance is the named-pipe equivalent, so neither host queues work it
    /// refuses to run.
    fn disconnect_and_reuse(&mut self) {
        // SAFETY: `raw` is a live server-pipe handle this value created and
        // owns; disconnecting it does not close it, so `Drop` still closes
        // exactly one handle. The invalid-value case is refused like `Drop`'s.
        unsafe {
            DisconnectNamedPipe(self.raw);
        }
    }

    fn into_stream(mut self) -> PipeStream {
        let raw = std::mem::replace(&mut self.raw, null_mut());
        PipeStream {
            raw,
            read_timeout: None,
        }
    }
}

impl Drop for PipeHandle {
    fn drop(&mut self) {
        if !self.raw.is_null() && self.raw != INVALID_HANDLE_VALUE {
            // SAFETY: `raw` is a handle this value opened itself and no other
            // owner holds; `Drop` runs once, and `INVALID_HANDLE_VALUE` is
            // refused above, so this closes exactly one live handle.
            unsafe {
                CloseHandle(self.raw);
            }
        }
    }
}

pub(crate) struct PipeStream {
    raw: HANDLE,
    /// How long a read may wait for the client's bytes before it gives up.
    ///
    /// A named pipe opened with `PIPE_WAIT` blocks in `ReadFile` until the peer
    /// sends something, and a blocking handle has no socket-style timeout to
    /// set. The server therefore polls for readable bytes with `PeekNamedPipe`
    /// and only calls `ReadFile` once there are some, so a client that connects
    /// and says nothing is dropped at this deadline instead of parking a worker
    /// forever.
    read_timeout: Option<Duration>,
}

// SAFETY: the handle is uniquely owned and Windows kernel handles have no
// thread affinity, so a connected pipe instance can move to its handler thread
// without aliasing any other owner.
unsafe impl Send for PipeStream {}

impl PipeStream {
    fn handle(&self) -> HANDLE {
        self.raw
    }

    /// Bounds how long this stream waits for the peer's next byte.
    pub(crate) fn set_read_timeout(&mut self, timeout: Option<Duration>) {
        self.read_timeout = Some(timeout.unwrap_or(Duration::MAX));
    }

    /// Whether the peer has sent anything yet.
    ///
    /// Reports `false` for a closed peer so the caller's read reports the same
    /// end-of-stream a blocking read would, rather than a timeout.
    fn peer_has_bytes(&self) -> io::Result<bool> {
        let mut available = 0;
        // SAFETY: `self.raw` is a live connected pipe handle owned by this
        // stream, the peek buffer is intentionally empty (null with a zero size,
        // which asks only for the byte count), and the two message-mode
        // out-parameters are optional (null). `available` is a live out-parameter.
        let peeked = unsafe {
            PeekNamedPipe(
                self.raw,
                null_mut(),
                0,
                null_mut(),
                &mut available,
                null_mut(),
            )
        };
        if peeked == 0 {
            // SAFETY: reads the calling thread's last-error slot; no arguments.
            let code = unsafe { GetLastError() };
            if code == ERROR_BROKEN_PIPE {
                return Ok(true);
            }
            return Err(io::Error::from_raw_os_error(code as i32));
        }
        Ok(available > 0)
    }

    /// Waits until the peer has sent a byte or the read deadline passes.
    fn wait_for_peer(&self, timeout: Duration) -> io::Result<()> {
        let deadline = Instant::now() + timeout;
        loop {
            if self.peer_has_bytes()? {
                return Ok(());
            }
            if Instant::now() >= deadline {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "the client sent nothing before the read deadline",
                ));
            }
            // 2 ms is the same polling interval the accept loop uses for a busy
            // pipe; a real client's frame is already in the buffer, so the first
            // peek almost always succeeds and this sleep is never taken.
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

impl Drop for PipeStream {
    fn drop(&mut self) {
        if !self.raw.is_null() && self.raw != INVALID_HANDLE_VALUE {
            // SAFETY: `raw` is the named-pipe handle this value created and
            // adopted; `Drop` runs once and the invalid-value case is refused
            // above, so exactly one live handle is closed here.
            unsafe {
                CloseHandle(self.raw);
            }
        }
    }
}

impl Read for PipeStream {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if buffer.is_empty() {
            return Ok(0);
        }
        if let Some(timeout) = self.read_timeout {
            self.wait_for_peer(timeout)?;
        }
        let count = buffer.len().min(u32::MAX as usize) as u32;
        let mut read = 0;
        // SAFETY: `buffer` is a live mutable slice of `count` bytes and
        // `count <= buffer.len()`, so the kernel writes only inside it; `read`
        // is a live out-parameter and the overlapped pointer is optional (null,
        // which is valid for a handle opened without `FILE_FLAG_OVERLAPPED`).
        let success =
            unsafe { ReadFile(self.raw, buffer.as_mut_ptr(), count, &mut read, null_mut()) };
        if success == 0 {
            // SAFETY: reads the calling thread's last-error slot; no arguments.
            let code = unsafe { GetLastError() };
            if code == ERROR_BROKEN_PIPE {
                return Ok(0);
            }
            return Err(io::Error::from_raw_os_error(code as i32));
        }
        Ok(read as usize)
    }
}

impl Write for PipeStream {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        if buffer.is_empty() {
            return Ok(0);
        }
        let count = buffer.len().min(u32::MAX as usize) as u32;
        let mut written = 0;
        // SAFETY: `buffer` is a live shared slice of `count` readable bytes and
        // `count <= buffer.len()`; `written` is a live out-parameter and the
        // overlapped pointer is optional (null).
        let success =
            unsafe { WriteFile(self.raw, buffer.as_ptr(), count, &mut written, null_mut()) };
        if success == 0 {
            // SAFETY: reads the calling thread's last-error slot; no arguments.
            return Err(io::Error::from_raw_os_error(
                unsafe { GetLastError() } as i32
            ));
        }
        Ok(written as usize)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

pub(crate) fn create_server_pipe(name: &str) -> Result<PipeHandle, IpcProtocolError> {
    let name: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
    let security = PrivateSecurityAttributes::new(OWNER_ONLY_DACL).map_err(IpcProtocolError::Io)?;
    // SAFETY: `name` is NUL-terminated UTF-16, `security` owns a live descriptor
    // for the duration of the call, and every other argument is a constant of the
    // right type. `PIPE_REJECT_REMOTE_CLIENTS` keeps the pipe local.
    let raw = unsafe {
        CreateNamedPipeW(
            name.as_ptr(),
            PIPE_ACCESS_DUPLEX,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            PIPE_INSTANCES,
            PIPE_BUFFER_BYTES,
            PIPE_BUFFER_BYTES,
            0,
            security.as_ptr(),
        )
    };
    if raw == INVALID_HANDLE_VALUE {
        // SAFETY: reads the calling thread's last-error slot; no arguments.
        return Err(IpcProtocolError::Io(io::Error::from_raw_os_error(
            unsafe { GetLastError() } as i32,
        )));
    }
    Ok(PipeHandle::new(raw))
}

pub(crate) fn connect(name: &str) -> Result<PipeStream, IpcProtocolError> {
    let name: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
    // SAFETY: `name` is NUL-terminated UTF-16, the template handle and the
    // security pointer are optional (null), and `OPEN_EXISTING` only attaches to
    // an existing pipe. The handle is checked before being adopted.
    let raw = unsafe {
        CreateFileW(
            name.as_ptr(),
            GENERIC_READ | GENERIC_WRITE,
            0,
            null(),
            OPEN_EXISTING,
            0,
            null_mut(),
        )
    };
    if raw == INVALID_HANDLE_VALUE {
        return Err(IpcProtocolError::EndpointUnavailable);
    }
    Ok(PipeStream {
        raw,
        read_timeout: None,
    })
}

pub(crate) fn serve(
    mut pipe: PipeHandle,
    pipe_name: &str,
    stopping: &Arc<AtomicBool>,
    handle_request: impl Fn(&mut PipeStream) -> Result<bool, IpcProtocolError> + Send + Sync + 'static,
) -> Result<(), IpcProtocolError> {
    let handle_request = Arc::new(handle_request);
    // The same cap the Unix accept loop enforces. Without it a local process
    // that connects in a loop grows one thread per connection until the host
    // runs out, while the Unix host refuses past `MAX_CONCURRENT_CONNECTIONS`.
    let connections = Arc::new(crate::server::ConnectionBudget::new(
        crate::server::MAX_CONCURRENT_CONNECTIONS,
    ));
    loop {
        if stopping.load(Ordering::SeqCst) {
            break;
        }
        // SAFETY: `pipe.raw` is a live server-pipe handle owned by `pipe` for the
        // whole loop, and the overlapped pointer is optional (null).
        let connected = unsafe { ConnectNamedPipe(pipe.raw, null_mut()) };
        // SAFETY: reads the calling thread's last-error slot; no arguments.
        if connected == 0 && unsafe { GetLastError() } != ERROR_PIPE_CONNECTED {
            if stopping.load(Ordering::SeqCst) {
                break;
            }
            // SAFETY: reads the calling thread's last-error slot; no arguments.
            // The connect above failed, so this is the code it left behind.
            return Err(IpcProtocolError::Io(io::Error::from_raw_os_error(
                unsafe { GetLastError() } as i32,
            )));
        }
        if stopping.load(Ordering::SeqCst) {
            break;
        }

        let Some(entered) = connections.try_enter() else {
            // At the cap, hand the instance back and keep draining: a caller
            // that retries gets its work served once a worker returns its
            // permit, and no thread is started that the cap does not own.
            pipe.disconnect_and_reuse();
            continue;
        };
        // Keep another instance ready before this request is dispatched so
        // consecutive CLI connections do not race the server's rebind.
        let next_pipe = next_server_pipe(pipe_name, stopping)?;
        let mut stream = pipe.into_stream();
        // The same handshake deadline the Unix accept loop sets. A blocking
        // named-pipe read has no timeout of its own, so without this a local
        // process that connects and says nothing parks a worker thread for as
        // long as the host lives, and eight of them take every instance.
        stream.set_read_timeout(Some(crate::server::HANDSHAKE_READ_TIMEOUT));
        let handle_request = Arc::clone(&handle_request);
        let worker_stopping = Arc::clone(stopping);
        let worker_name = pipe_name.to_string();
        // A motion render can take seconds. Serve each connection on its own
        // thread, exactly like the Unix accept loop, so a render never queues
        // preview, queries or edits behind it; the project host state is still
        // serialised by its own mutex.
        std::thread::spawn(move || {
            let _permit = entered;
            let shutdown = match handle_request(&mut stream) {
                Ok(shutdown) => {
                    // SAFETY: `stream` owns a live connected pipe handle. Flushing
                    // it before disconnecting is what makes the last response
                    // reach the client instead of being dropped with the instance.
                    unsafe {
                        FlushFileBuffers(stream.handle());
                    }
                    shutdown
                }
                Err(_) => false,
            };
            // SAFETY: same owned, still-open handle; `disconnect_and_reuse` is the
            // only operation, and `stream` is dropped immediately after.
            unsafe {
                DisconnectNamedPipe(stream.handle());
            }
            drop(stream);
            if shutdown {
                worker_stopping.store(true, Ordering::SeqCst);
                // The accept loop is already parked in ConnectNamedPipe on the
                // next instance, so a shutdown has to arrive as a connection
                // for it to observe the stop and return.
                wake(&worker_name);
            }
        });
        pipe = next_pipe;
    }
    Ok(())
}

/// Creates the next pipe instance, waiting for a free slot when every instance
/// is already serving a request. This mirrors an accept backlog instead of
/// failing the whole server while clients are active.
fn next_server_pipe(
    pipe_name: &str,
    stopping: &Arc<AtomicBool>,
) -> Result<PipeHandle, IpcProtocolError> {
    loop {
        match create_server_pipe(pipe_name) {
            Ok(pipe) => return Ok(pipe),
            Err(error) if stopping.load(Ordering::SeqCst) => return Err(error),
            Err(IpcProtocolError::Io(error))
                if error.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) =>
            {
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(error) => return Err(error),
        }
    }
}

pub(crate) fn wake(name: &str) {
    for _ in 0..100 {
        if connect(name).is_ok() {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::windows::io::AsRawHandle, ptr::addr_of};
    use windows_sys::Win32::{
        Foundation::ERROR_SUCCESS,
        Security::Authorization::{
            ConvertStringSidToSidW, GetSecurityInfo, SE_FILE_OBJECT, SE_KERNEL_OBJECT,
        },
        Security::{
            ACCESS_ALLOWED_ACE, ACE_HEADER, ACL_SIZE_INFORMATION, AclSizeInformation,
            DACL_SECURITY_INFORMATION, EqualSid, GetAce, GetAclInformation,
            OWNER_SECURITY_INFORMATION,
        },
        Storage::FileSystem::{
            FILE_FLAG_BACKUP_SEMANTICS, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
        },
        System::SystemServices::ACCESS_ALLOWED_ACE_TYPE,
    };

    struct LocalAllocation(*mut std::ffi::c_void);

    impl Drop for LocalAllocation {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: `0` was returned by one of the `Local*` allocations
                // and is freed exactly once, here; the null case is refused
                // above. `LocalFree` takes the same pointer type it returned.
                unsafe {
                    LocalFree(self.0);
                }
            }
        }
    }

    fn has_owner_only_dacl(handle: HANDLE, object_type: i32) -> io::Result<bool> {
        // SAFETY: `handle` is a live handle of the object named by
        // `object_type`, borrowed for this call. Every out-parameter is a local
        // that Windows either fills or leaves as the null it started as, and
        // each returned allocation is wrapped in `LocalAllocation` so it is
        // released on every path, including the early returns below.
        unsafe {
            let mut owner = null_mut();
            let mut dacl = null_mut();
            let mut descriptor = null_mut();
            let result = GetSecurityInfo(
                handle,
                object_type,
                OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
                &mut owner,
                null_mut(),
                &mut dacl,
                null_mut(),
                &mut descriptor,
            );
            if result != ERROR_SUCCESS {
                return Err(io::Error::from_raw_os_error(result as i32));
            }
            let _descriptor = LocalAllocation(descriptor);
            if owner.is_null() || dacl.is_null() {
                return Ok(false);
            }

            let mut size = ACL_SIZE_INFORMATION::default();
            if GetAclInformation(
                dacl,
                (&mut size as *mut ACL_SIZE_INFORMATION).cast(),
                size_of::<ACL_SIZE_INFORMATION>() as u32,
                AclSizeInformation,
            ) == 0
                || size.AceCount != 1
            {
                return Ok(false);
            }

            let mut ace = null_mut();
            if GetAce(dacl, 0, &mut ace) == 0 || ace.is_null() {
                return Ok(false);
            }
            let header = &*ace.cast::<ACE_HEADER>();
            if header.AceType != ACCESS_ALLOWED_ACE_TYPE as u8 {
                return Ok(false);
            }
            let allowed = &*ace.cast::<ACCESS_ALLOWED_ACE>();
            let ace_sid = addr_of!(allowed.SidStart).cast_mut().cast();
            let owner_rights_text: Vec<u16> = "S-1-3-4".encode_utf16().chain(Some(0)).collect();
            let mut owner_rights = null_mut();
            if ConvertStringSidToSidW(owner_rights_text.as_ptr(), &mut owner_rights) == 0 {
                return Err(last_windows_error());
            }
            let _owner_rights = LocalAllocation(owner_rights);
            Ok(EqualSid(ace_sid, owner_rights) != 0)
        }
    }

    fn open_directory_for_security(path: &std::path::Path) -> io::Result<HANDLE> {
        let path: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        // SAFETY: `path` is NUL-terminated UTF-16 that outlives the call, the
        // file template argument is null, and `FILE_FLAG_BACKUP_SEMANTICS` is
        // what makes a directory openable by `CreateFileW`. The result is
        // checked against `INVALID_HANDLE_VALUE` by the caller.
        let handle = unsafe {
            CreateFileW(
                path.as_ptr(),
                READ_CONTROL,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                null(),
                OPEN_EXISTING,
                FILE_FLAG_BACKUP_SEMANTICS,
                null_mut(),
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            Err(last_windows_error())
        } else {
            Ok(handle)
        }
    }

    #[test]
    fn a_client_that_says_nothing_is_dropped_at_the_handshake_deadline() {
        // A silent client is the cheapest local denial of service: it holds a
        // worker thread and one pipe instance for as long as the host lives.
        // The Unix accept loop bounds it with a socket read timeout; a blocking
        // named pipe has no such timeout, so this stream polls instead. The
        // proof is that a read against a connected-but-silent peer returns
        // `TimedOut` after roughly the deadline instead of never returning.
        let pipe_name = format!(r"\\.\pipe\or-ipc-silent-{}", uuid::Uuid::new_v4());
        let pipe = create_server_pipe(&pipe_name).unwrap();
        let connect_name = pipe_name.clone();
        let client = std::thread::spawn(move || connect(&connect_name));
        // SAFETY: `pipe.raw` is a live server-pipe instance owned by `pipe` for
        // the whole call, and the overlapped pointer is optional (null).
        let connected = unsafe { ConnectNamedPipe(pipe.raw, null_mut()) };
        if connected == 0 {
            // SAFETY: reads the calling thread's last-error slot; no arguments.
            assert_eq!(unsafe { GetLastError() }, ERROR_PIPE_CONNECTED);
        }
        let client = client.join().unwrap().unwrap();
        let mut stream = pipe.into_stream();
        let deadline = Duration::from_millis(300);
        stream.set_read_timeout(Some(deadline));

        let started = Instant::now();
        let error = stream.read(&mut [0u8; 4]).unwrap_err();
        let waited = started.elapsed();

        assert_eq!(error.kind(), io::ErrorKind::TimedOut, "{error}");
        // The polling interval must not turn the deadline into a spin or a
        // stretch: the read gives up after the deadline and not much later.
        assert!(waited >= deadline, "gave up after {waited:?}");
        assert!(
            waited < deadline + Duration::from_secs(2),
            "the deadline was not honoured: {waited:?}"
        );
        drop(stream);
        drop(client);
    }

    #[test]
    fn runtime_directory_descriptor_and_named_pipe_have_owner_only_dacls() {
        let directory =
            std::env::temp_dir().join(format!("or-ipc-private-{}", uuid::Uuid::new_v4()));
        create_private_directory(&directory).unwrap();
        let descriptor = directory.join("endpoint.json");
        let file = create_private_file(&descriptor).unwrap();
        let directory_handle = open_directory_for_security(&directory).unwrap();
        let pipe_name = format!(r"\\.\pipe\or-ipc-private-{}", uuid::Uuid::new_v4());
        let pipe = create_server_pipe(&pipe_name).unwrap();

        assert!(has_owner_only_dacl(directory_handle, SE_FILE_OBJECT).unwrap());
        assert!(has_owner_only_dacl(file.as_raw_handle() as HANDLE, SE_FILE_OBJECT).unwrap());
        assert!(has_owner_only_dacl(pipe.raw, SE_KERNEL_OBJECT).unwrap());

        // SAFETY: the test opened this handle for the length of the assertion
        // above and closes it exactly once here.
        unsafe {
            CloseHandle(directory_handle);
        }
        drop(pipe);
        drop(file);
        fs::remove_dir_all(directory).unwrap();
    }
}
