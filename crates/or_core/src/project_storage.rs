use crate::{ProjectCodecError, ProjectDocument, decode_project, encode_project};
#[cfg(any(windows, test))]
use std::time::Duration;
use std::{
    error::Error,
    ffi::OsString,
    fmt,
    fs::{self, File, OpenOptions},
    io::{self, BufWriter, Read, Write},
    path::{Path, PathBuf},
};
use uuid::Uuid;

/// Maximum encoded project size accepted by the filesystem storage boundary.
pub const MAX_PROJECT_FILE_BYTES: u64 = 64 * 1024 * 1024;
const TEMP_FILE_ATTEMPTS: usize = 8;

/// Reads and validates a bounded `.orproj` document.
pub fn load_project_file(path: impl AsRef<Path>) -> Result<ProjectDocument, ProjectStorageError> {
    let file = File::open(path).map_err(ProjectStorageError::Io)?;
    if file.metadata().map_err(ProjectStorageError::Io)?.len() > MAX_PROJECT_FILE_BYTES {
        return Err(ProjectStorageError::TooLarge {
            max_bytes: MAX_PROJECT_FILE_BYTES,
        });
    }

    let mut bytes = Vec::new();
    file.take(MAX_PROJECT_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(ProjectStorageError::Io)?;
    if bytes.len() as u64 > MAX_PROJECT_FILE_BYTES {
        return Err(ProjectStorageError::TooLarge {
            max_bytes: MAX_PROJECT_FILE_BYTES,
        });
    }

    let encoded = std::str::from_utf8(&bytes).map_err(|_| ProjectStorageError::InvalidUtf8)?;
    decode_project(encoded).map_err(ProjectStorageError::Codec)
}

/// Writes canonical project state using a same-directory temporary file and atomic replace.
///
/// Success is reported only after the project file and its parent directory have reached
/// the platform's durability boundary. If that final boundary fails after replacement,
/// `DurabilityUncertain` reports that the new destination may already be present.
pub fn save_project_file_atomic(
    path: impl AsRef<Path>,
    document: &ProjectDocument,
) -> Result<(), ProjectStorageError> {
    let encoded = encode_project(document).map_err(ProjectStorageError::Codec)?;
    if encoded.len() as u64 > MAX_PROJECT_FILE_BYTES {
        return Err(ProjectStorageError::TooLarge {
            max_bytes: MAX_PROJECT_FILE_BYTES,
        });
    }

    atomic_replace_bytes(path.as_ref(), encoded.as_bytes())
}

/// Creates a new project file without replacing a destination created by another process.
///
/// The fully written and synced sibling is installed with a hard link, which fails atomically
/// when the destination already exists on the same filesystem.
pub(crate) fn create_project_file_new(
    path: &Path,
    document: &ProjectDocument,
) -> Result<(), ProjectStorageError> {
    let encoded = encode_project(document).map_err(ProjectStorageError::Codec)?;
    if encoded.len() as u64 > MAX_PROJECT_FILE_BYTES {
        return Err(ProjectStorageError::TooLarge {
            max_bytes: MAX_PROJECT_FILE_BYTES,
        });
    }

    let target_name = path.file_name().ok_or_else(|| {
        ProjectStorageError::Io(io::Error::new(
            io::ErrorKind::InvalidInput,
            "project path must name a file",
        ))
    })?;
    let parent = parent_directory(path);
    let (temporary_path, file) = create_temporary_file(parent, target_name)?;
    if let Err(error) = write_temporary_file(file, encoded.as_bytes()) {
        let _ = fs::remove_file(&temporary_path);
        return Err(error);
    }

    if let Err(error) = fs::hard_link(&temporary_path, path) {
        let _ = fs::remove_file(&temporary_path);
        return Err(if error.kind() == io::ErrorKind::AlreadyExists {
            ProjectStorageError::DestinationExists
        } else {
            ProjectStorageError::Install(error)
        });
    }

    fs::remove_file(&temporary_path).map_err(ProjectStorageError::DurabilityUncertain)?;
    sync_parent(parent).map_err(ProjectStorageError::DurabilityUncertain)
}

/// Atomically replaces a destination file with an already-written sibling.
///
/// Unlike [`atomic_replace_bytes`], the staged source already exists: this
/// publishes staged work (for example a completed export) through the same
/// durability boundary, including Windows replace-existing semantics, so saving
/// over an existing destination cannot leave a half-written file.
pub fn replace_published_file(
    source: &Path,
    destination: &Path,
) -> Result<(), ProjectStorageError> {
    if source.file_name().is_none() || destination.file_name().is_none() {
        return Err(ProjectStorageError::Io(io::Error::new(
            io::ErrorKind::InvalidInput,
            "published file paths must name a file",
        )));
    }
    if let Err(error) = replace_file(source, destination) {
        return Err(ProjectStorageError::Replace(error));
    }
    sync_parent(parent_directory(destination)).map_err(ProjectStorageError::DurabilityUncertain)
}

/// Atomically replaces a file with bytes using the shared storage durability boundary.
///
/// This stays crate-private so only the project and recovery storage APIs can use it.
pub fn atomic_replace_bytes(path: &Path, contents: &[u8]) -> Result<(), ProjectStorageError> {
    let target_name = path.file_name().ok_or_else(|| {
        ProjectStorageError::Io(io::Error::new(
            io::ErrorKind::InvalidInput,
            "project path must name a file",
        ))
    })?;
    let parent = parent_directory(path);
    let (temporary_path, file) = create_temporary_file(parent, target_name)?;

    let write_result = write_temporary_file(file, contents);
    if let Err(error) = write_result {
        let _ = fs::remove_file(&temporary_path);
        return Err(error);
    }

    if let Err(error) = replace_file(&temporary_path, path) {
        let _ = fs::remove_file(&temporary_path);
        // A transient code that survived every retry means the destination was
        // busy for the whole window, which is a different thing from a bad path
        // and deserves a message the user can act on. The exception is a
        // destination that is a directory: Windows answers that with the same
        // ERROR_ACCESS_DENIED, but no amount of waiting frees it, and "close the
        // project in the other program" is then advice that cannot work.
        return Err(if is_busy_replace_error(&error) && !path.is_dir() {
            ProjectStorageError::DestinationBusy(error)
        } else {
            ProjectStorageError::Replace(error)
        });
    }

    sync_parent(parent).map_err(ProjectStorageError::DurabilityUncertain)
}

/// Failures while reading, validating, or durably replacing a project file.
#[derive(Debug)]
pub enum ProjectStorageError {
    Io(io::Error),
    TooLarge {
        max_bytes: u64,
    },
    InvalidUtf8,
    Codec(ProjectCodecError),
    TemporaryFile {
        operation: TempFileOperation,
        source: io::Error,
    },
    Replace(io::Error),
    /// The destination is held open by another program, so the atomic replace
    /// could not land inside the retry window.
    ///
    /// Distinct from [`Self::Replace`] because the cause is actionable and the
    /// raw Windows code is not: a sharing violation surfaces as
    /// `ERROR_ACCESS_DENIED` (5), which reports itself as "Access is denied" and
    /// sends the user to look at permissions that were never the problem.
    DestinationBusy(io::Error),
    DestinationExists,
    Install(io::Error),
    DurabilityUncertain(io::Error),
}

impl fmt::Display for ProjectStorageError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "project file I/O failed: {error}"),
            Self::TooLarge { max_bytes } => {
                write!(formatter, "project file exceeds the {max_bytes}-byte limit")
            }
            Self::InvalidUtf8 => formatter.write_str("project file is not valid UTF-8"),
            Self::Codec(error) => write!(formatter, "project document is invalid: {error}"),
            Self::TemporaryFile { operation, source } => {
                write!(
                    formatter,
                    "temporary project file {operation} failed: {source}"
                )
            }
            Self::Replace(error) => write!(formatter, "project file replacement failed: {error}"),
            Self::DestinationBusy(_) => formatter
                .write_str("the project file is open in another program; close it and save again"),
            Self::DestinationExists => {
                formatter.write_str("a file already exists at the new project location")
            }
            Self::Install(error) => {
                write!(formatter, "new project file installation failed: {error}")
            }
            Self::DurabilityUncertain(error) => write!(
                formatter,
                "project file was replaced, but its directory could not be synced: {error}"
            ),
        }
    }
}

impl Error for ProjectStorageError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io(error)
            | Self::Replace(error)
            | Self::DestinationBusy(error)
            | Self::Install(error)
            | Self::DurabilityUncertain(error)
            | Self::TemporaryFile { source: error, .. } => Some(error),
            Self::Codec(error) => Some(error),
            Self::DestinationExists | Self::TooLarge { .. } | Self::InvalidUtf8 => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TempFileOperation {
    Create,
    Write,
    Flush,
    Sync,
}

impl fmt::Display for TempFileOperation {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Create => "creation",
            Self::Write => "write",
            Self::Flush => "flush",
            Self::Sync => "sync",
        })
    }
}

pub(crate) fn parent_directory(path: &Path) -> &Path {
    path.parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
}

fn create_temporary_file(
    parent: &Path,
    target_name: &std::ffi::OsStr,
) -> Result<(PathBuf, File), ProjectStorageError> {
    let mut last_collision = None;
    for _ in 0..TEMP_FILE_ATTEMPTS {
        let mut temporary_name = OsString::from(".");
        temporary_name.push(target_name);
        temporary_name.push(format!(".or-tmp-{}", Uuid::new_v4()));
        let temporary_path = parent.join(temporary_name);
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary_path)
        {
            Ok(file) => return Ok((temporary_path, file)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                last_collision = Some(error);
            }
            Err(source) => {
                return Err(ProjectStorageError::TemporaryFile {
                    operation: TempFileOperation::Create,
                    source,
                });
            }
        }
    }

    Err(ProjectStorageError::TemporaryFile {
        operation: TempFileOperation::Create,
        source: last_collision
            .unwrap_or_else(|| io::Error::other("temporary project file attempts were exhausted")),
    })
}

fn write_temporary_file(file: File, contents: &[u8]) -> Result<(), ProjectStorageError> {
    let mut writer = BufWriter::new(file);
    writer
        .write_all(contents)
        .map_err(|source| ProjectStorageError::TemporaryFile {
            operation: TempFileOperation::Write,
            source,
        })?;
    writer
        .flush()
        .map_err(|source| ProjectStorageError::TemporaryFile {
            operation: TempFileOperation::Flush,
            source,
        })?;
    writer
        .get_ref()
        .sync_all()
        .map_err(|source| ProjectStorageError::TemporaryFile {
            operation: TempFileOperation::Sync,
            source,
        })
}

#[cfg(unix)]
fn replace_file(temporary_path: &Path, destination: &Path) -> io::Result<()> {
    fs::rename(temporary_path, destination)
}

#[cfg(windows)]
fn replace_file(temporary_path: &Path, destination: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
    };

    fn wide_path(path: &Path) -> io::Result<Vec<u16>> {
        let mut wide: Vec<_> = path.as_os_str().encode_wide().collect();
        if wide.contains(&0) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "project path contains a null character",
            ));
        }
        wide.push(0);
        Ok(wide)
    }

    let source = wide_path(temporary_path)?;
    let destination = wide_path(destination)?;
    // Both names are same-directory siblings; replacement is atomic and requests
    // write-through.
    //
    // A replace can still fail with a sharing violation that has nothing to do
    // with the caller: Windows refuses `MoveFileExW` while any other handle has
    // the destination open, and an antivirus scanner or the search indexer opens
    // a freshly written `.orproj` for a few milliseconds on its own schedule.
    // Measured 2026-11-12: one `cargo test` run failed a save with "Access is
    // denied. (os error 5)" and four reruns of the same test were clean.
    //
    // Retrying those two codes is safe because the operation is idempotent and
    // the temporary sibling is untouched by a failed attempt: either the rename
    // happened or it did not, and nothing was written in between. Every other
    // error is returned at once, so a genuine permission problem is still
    // reported immediately rather than after a delay.
    let mut attempt = 0_u32;
    loop {
        // SAFETY: both pointers are NUL-terminated UTF-16 buffers owned by the
        // caller for the whole retry loop; `MOVEFILE_WRITE_THROUGH` is a constant
        // flag and the call has no out-parameters. Each attempt is idempotent, so
        // repeating it after a transient sharing violation changes nothing that
        // the previous attempt already completed.
        let moved = unsafe {
            MoveFileExW(
                source.as_ptr(),
                destination.as_ptr(),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        };
        if moved != 0 {
            return Ok(());
        }
        let error = io::Error::last_os_error();
        if !is_transient_replace_failure(&error) || attempt + 1 >= REPLACE_ATTEMPTS {
            return Err(error);
        }
        attempt += 1;
        std::thread::sleep(replace_backoff(attempt));
    }
}

/// How many times `replace_file` tries before reporting a Windows sharing
/// violation.
///
/// Eight attempts over roughly 190 ms. The earlier window (five attempts, ~31 ms)
/// was chosen for a scanner's first pass, and it covered that: eight isolated
/// re-runs of the failing test passed. It did **not** cover the same save made
/// while the rest of a full test suite is running — measured 2026-11-16, one
/// `DestinationBusy` failure inside `cargo test --workspace` with the suite's
/// other binaries writing files at the same time, on a test that passes alone.
/// A save is a user-initiated action, so the honest budget is "long enough to
/// outlast another process' write burst", not "inside one frame": the stall a
/// person feels is the whole save, and a failed save costs them the edit.
#[cfg(any(windows, test))]
pub(crate) const REPLACE_ATTEMPTS: u32 = 8;

/// How long a caller-level save keeps outlasting a busy destination.
///
/// The file layer's window above is sized for a contended **destination** — one
/// scanner pass over one file. Measured 2026-11-26 on a loaded Windows host, a
/// project file stayed un-replaceable for **3.688 s**, which is a contended
/// **machine**: many writers at once, each getting a slice of the scanner. This
/// budget is twice that measurement, because the number to beat is the worst
/// case observed and not the typical one, and because a save is the action whose
/// failure costs the person their edit.
///
/// It is deliberately spent only by an explicit save: an autosave checkpoint that
/// went away for eight seconds would block the session it exists to protect.
pub(crate) const SAVE_OUTLAST: std::time::Duration = std::time::Duration::from_millis(8_000);

/// Pause between caller-level outlast attempts.
///
/// Fifty milliseconds is longer than one file-layer window's first backoff and
/// far shorter than the whole 3.688 s stall, so an attempt that succeeds once the
/// holder lets go is noticed within one frame rather than at the end of the
/// budget.
pub(crate) const SAVE_OUTLAST_BACKOFF: std::time::Duration = std::time::Duration::from_millis(50);

/// Whether a failed replacement may succeed if it is retried.
///
/// `ERROR_ACCESS_DENIED` (5) is how `MoveFileExW` reports a destination that is
/// open elsewhere; `ERROR_SHARING_VIOLATION` (32) is the same condition reported
/// by a different layer. Everything else — a read-only parent, a missing
/// directory, a path that is not a file — is permanent for this call.
#[cfg(any(windows, test))]
pub(crate) fn is_transient_replace_failure(error: &io::Error) -> bool {
    matches!(error.raw_os_error(), Some(5) | Some(32))
}

/// Whether an exhausted replacement failure was the destination being busy.
///
/// Compiled everywhere because the error the caller builds has to name this case
/// on every platform; only Windows produces these codes, so on other platforms it
/// answers false and the raw `Replace` error stands.
fn is_busy_replace_error(error: &io::Error) -> bool {
    matches!(error.raw_os_error(), Some(5) | Some(32))
}

/// Exponentially growing pause between replacement attempts, capped so the
/// whole retry window stays inside a frame budget.
#[cfg(any(windows, test))]
pub(crate) fn replace_backoff(attempt: u32) -> Duration {
    // 5, 10, 20, 40, then 64: a short first retry so the common case (a handle
    // released immediately) costs nothing, and a longer tail so a burst from
    // another process is outlasted rather than reported as a failure.
    const CAP: Duration = Duration::from_millis(64);
    let millis = 5_u64 << attempt.saturating_sub(1).min(5);
    Duration::from_millis(millis).min(CAP)
}

#[cfg(not(any(unix, windows)))]
fn replace_file(_temporary_path: &Path, _destination: &Path) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "atomic project replacement is unsupported on this platform",
    ))
}

#[cfg(unix)]
fn sync_parent(parent: &Path) -> io::Result<()> {
    File::open(parent)?.sync_all()
}

#[cfg(windows)]
fn sync_parent(_parent: &Path) -> io::Result<()> {
    // MoveFileExW was called with MOVEFILE_WRITE_THROUGH during replacement.
    Ok(())
}

#[cfg(not(any(unix, windows)))]
fn sync_parent(_parent: &Path) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "project directory durability sync is unsupported on this platform",
    ))
}

#[cfg(test)]
mod tests {
    use super::{
        ProjectStorageError, REPLACE_ATTEMPTS, create_temporary_file, is_transient_replace_failure,
        parent_directory, replace_backoff, replace_file, save_project_file_atomic,
    };
    use std::{error::Error, fs, io, path::PathBuf};
    use uuid::Uuid;

    struct TestDirectory(PathBuf);

    impl TestDirectory {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!("or-core-storage-{}", Uuid::new_v4()));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn temporary_file_is_created_as_a_sibling_of_the_destination() {
        let directory = TestDirectory::new();
        let destination = directory.0.join("example.orproj");
        let (temporary_path, file) = create_temporary_file(
            parent_directory(&destination),
            destination.file_name().unwrap(),
        )
        .unwrap();

        assert_eq!(temporary_path.parent(), destination.parent());
        assert!(temporary_path.exists());
        drop(file);
        fs::remove_file(temporary_path).unwrap();
    }

    #[test]
    fn a_busy_destination_is_retried_but_a_permanent_failure_is_not() {
        // The retry exists for the Windows case measured on 2026-11-12: a save
        // failed with "Access is denied. (os error 5)" because a scanner had the
        // destination open, and four reruns were clean. Retrying is only correct
        // for the two sharing codes; a read-only parent or a missing directory
        // must be reported at once instead of after a pause.
        use std::io;
        assert!(is_transient_replace_failure(&io::Error::from_raw_os_error(
            5
        )));
        assert!(is_transient_replace_failure(&io::Error::from_raw_os_error(
            32
        )));
        for permanent in [2, 3, 13, 183] {
            assert!(
                !is_transient_replace_failure(&io::Error::from_raw_os_error(permanent)),
                "os error {permanent} is not a sharing violation"
            );
        }
        assert!(!is_transient_replace_failure(&io::Error::from(
            io::ErrorKind::NotFound
        )));
    }

    #[test]
    fn a_directory_destination_is_not_reported_as_a_busy_file() {
        // Windows answers `MoveFileExW` into a directory with ERROR_ACCESS_DENIED,
        // the same code a file held open by another program produces. Telling the
        // user to close the other program cannot help here, so the directory case
        // has to keep the raw replacement error.
        let directory = std::env::temp_dir().join(format!("or-core-locked-{}", Uuid::new_v4()));
        fs::create_dir(&directory).expect("create the target directory");
        let outcome = save_project_file_atomic(&directory, &crate::ProjectDocument::new("busy"));
        let preserved = directory.is_dir();
        let _ = fs::remove_dir_all(&directory);
        assert!(preserved, "the directory must survive a failed save");
        match outcome {
            Err(ProjectStorageError::Replace(_)) => {}
            Err(other) => panic!("a directory destination reported {other:?}"),
            Ok(()) => panic!("saving onto a directory must fail"),
        }
    }

    /// The window must outlast another process' write burst, and must not
    /// outlast a person's patience.
    ///
    /// The previous version of this test asserted the window stayed inside one
    /// frame at 30 fps — a bound chosen for a preview tick, applied to a save. A
    /// save is not a frame: nothing is animating while it runs, and the cost of
    /// giving up early is a lost edit rather than one dropped frame. The failure
    /// that motivated the change happened inside a full suite with other binaries
    /// writing at the same time, on a test that passes alone.
    #[test]
    fn the_replace_retry_window_outlasts_another_process_and_still_ends() {
        let total: std::time::Duration = (1..REPLACE_ATTEMPTS).map(replace_backoff).sum();
        assert_eq!(
            total,
            std::time::Duration::from_millis(267),
            "5+10+20+40+64+64+64 = 267 ms of backoff over seven retries"
        );
        assert!(
            total >= std::time::Duration::from_millis(100),
            "a burst from another process must be outlasted, not raced: {total:?}"
        );
        assert!(
            total <= std::time::Duration::from_millis(400),
            "a genuinely locked file must still report rather than hang: {total:?}"
        );
        assert_eq!(
            replace_backoff(9),
            std::time::Duration::from_millis(64),
            "the backoff must stay capped"
        );
        assert!(
            replace_backoff(1) < replace_backoff(2),
            "the first retry must be shorter than the last"
        );
    }

    /// A destination that stays busy must say so, in words a user can act on.
    ///
    /// `MoveFileExW` reports a file held open elsewhere as `ERROR_ACCESS_DENIED`,
    /// so the raw error reads "Access is denied" and sends the user to look at
    /// permissions. Measured on Windows: a lock released 35.9 ms after the save
    /// starts already fails, and the message the GUI showed was
    /// "project file replacement failed: Access is denied. (os error 5)" while the
    /// CLI showed "local IPC server state rejected the request" — the first
    /// misleading, the second simply wrong. Both now come from this variant.
    #[test]
    fn an_exhausted_sharing_violation_names_the_real_cause() {
        let mut busy = ProjectStorageError::DestinationBusy(io::Error::from_raw_os_error(5));
        let message = busy.to_string();
        assert!(
            message.contains("open in another program"),
            "the message must name the cause: {message}"
        );
        assert!(
            !message.contains("denied"),
            "a sharing violation is not a permission problem: {message}"
        );
        // The underlying error is still reachable for a bug report.
        assert!(busy.source().is_some());
        let _ = &mut busy;

        // A genuinely permanent replacement failure keeps the raw detail, because
        // the operating system's words are the only clue for that class.
        let permanent = ProjectStorageError::Replace(io::Error::from_raw_os_error(3));
        assert!(permanent.to_string().contains("replacement failed"));
    }

    #[test]
    fn failed_platform_replacement_does_not_remove_the_destination() {
        let directory = TestDirectory::new();
        let source = directory.0.join("missing-temp");
        let destination = directory.0.join("existing.orproj");
        fs::write(&destination, b"preserve this").unwrap();

        assert!(replace_file(&source, &destination).is_err());
        assert_eq!(fs::read(&destination).unwrap(), b"preserve this");
    }
}
