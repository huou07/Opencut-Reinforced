use crate::{ProjectCodecError, ProjectDocument, encode_project_bytes};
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

/// The JSON text of a `.orproj` file: the whole file for a schema <= 21
/// document, or the compact JSON header line for a schema 22 file (whose blob
/// payloads live in a binary store after that line).
///
/// For tools that only inspect the document's JSON (audit, reports) without
/// decoding blob payloads.
pub fn project_json_text(path: impl AsRef<Path>) -> Result<String, ProjectStorageError> {
    let bytes = fs::read(path.as_ref()).map_err(ProjectStorageError::Io)?;
    if let Ok(text) = std::str::from_utf8(&bytes)
        && serde_json::from_str::<serde_json::Value>(text).is_ok()
    {
        return Ok(text.to_owned());
    }
    let Some(position) = bytes.iter().position(|byte| *byte == b'\n') else {
        return Err(ProjectStorageError::InvalidUtf8);
    };
    let header =
        std::str::from_utf8(&bytes[..position]).map_err(|_| ProjectStorageError::InvalidUtf8)?;
    Ok(header.to_owned())
}

/// Reads and validates a bounded `.orproj` document.
pub fn load_project_file(path: impl AsRef<Path>) -> Result<ProjectDocument, ProjectStorageError> {
    let path = path.as_ref();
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

    // Schema <= 21 files are UTF-8 JSON; schema 22 files are a JSON header line
    // plus a binary blob store, so the whole document is decoded as bytes. A
    // file whose leading JSON line is not text is still reported as invalid
    // UTF-8 rather than as a damaged project.
    let (mut document, had_agent_context, manual_notes) =
        crate::project_document::decode_project_bytes_deferred(&bytes).map_err(|error| {
            if std::str::from_utf8(&bytes).is_err() && !bytes.contains(&b'\n') {
                ProjectStorageError::InvalidUtf8
            } else {
                ProjectStorageError::Codec(error)
            }
        })?;
    let project_dir = path.parent().unwrap_or_else(|| Path::new("."));
    document
        .resolve_project_media_sources(project_dir)
        .map_err(|_| ProjectStorageError::Codec(ProjectCodecError::InvalidV21Data))?;
    // The derived context hashes the resolved media payload, so it is rebuilt
    // after resolution (the schema-22 file itself stores no context).
    crate::project_wire::restore_derived_context(
        &mut document,
        had_agent_context,
        manual_notes.as_deref(),
    );
    Ok(document)
}

fn encode_project_for_storage(
    path: &Path,
    document: &ProjectDocument,
) -> Result<Vec<u8>, ProjectStorageError> {
    let project_dir = path.parent().unwrap_or_else(|| Path::new("."));
    let stored = document
        .project_media_for_storage(project_dir)
        .map_err(|_| ProjectStorageError::Codec(ProjectCodecError::InvalidV21Data))?;
    encode_project_bytes(&stored).map_err(ProjectStorageError::Codec)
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
    let path = path.as_ref();
    let encoded = encode_project_for_storage(path, document)?;
    if encoded.len() as u64 > MAX_PROJECT_FILE_BYTES {
        return Err(ProjectStorageError::TooLarge {
            max_bytes: MAX_PROJECT_FILE_BYTES,
        });
    }

    atomic_replace_bytes(path, &encoded)
}

/// Creates a new project file without replacing a destination created by another process.
///
/// The fully written and synced sibling is installed with a hard link, which fails atomically
/// when the destination already exists on the same filesystem.
pub(crate) fn create_project_file_new(
    path: &Path,
    document: &ProjectDocument,
) -> Result<(), ProjectStorageError> {
    let encoded = encode_project_for_storage(path, document)?;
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
    if let Err(error) = write_temporary_file(file, &encoded) {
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
///
/// It OUTLASTS a destination another program holds, and it is the only publish
/// this crate offers. There used to be two — one that failed fast and one that
/// waited — and the fast one was chosen for exports, which is the caller with
/// the most to lose: the file behind `source` is the product of the entire
/// render, so failing to publish a finished two-minute encode because a viewer
/// had the old file open for half a second throws the work away and leaves
/// nothing to show for it. A second entry point would let that choice be made
/// wrongly again, so there is one, and it always waits out
/// [`DESTINATION_OUTLAST`] on a lock that may let go.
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
    outlast_busy_rename(
        || replace_file(source, destination),
        |error| replace_failure(destination, error),
        DESTINATION_OUTLAST,
        DESTINATION_OUTLAST_BACKOFF,
    )?;
    sync_parent(parent_directory(destination)).map_err(ProjectStorageError::DurabilityUncertain)
}

/// Runs one rename until it lands, the budget expires, or waiting cannot help.
///
/// Split out so a lane can prove all three endings: a destination another
/// program holds is the one state a portable test cannot arrange, and the edges
/// — the attempt that succeeds late, the budget that runs out, the permanent
/// failure that must not be waited on — are the whole behaviour.
///
/// `classify` is the ONE decision about what a failure means, and the wait is
/// derived from it rather than made beside it: a caller that decided twice —
/// once whether to wait and once what to report — could drop the second answer
/// and still pass every lane, which is exactly what happened when this had a
/// separate `is_held` predicate. The two publishes differ only in `classify`: a
/// file publish must not call a DIRECTORY busy (Windows reports
/// `ERROR_ACCESS_DENIED` for a directory destination too, and no wait frees
/// it), while an image sequence publishes by renaming a directory on purpose
/// and must treat exactly that case as temporary.
pub fn outlast_busy_rename(
    mut attempt: impl FnMut() -> Result<(), io::Error>,
    classify: impl Fn(io::Error) -> ProjectStorageError,
    outlast: std::time::Duration,
    backoff: std::time::Duration,
) -> Result<(), ProjectStorageError> {
    // Recorded where the budget is SPENT rather than where it is named: a lane
    // that read a constant at the call site passed happily while the call itself
    // handed the loop zero.
    #[cfg(test)]
    LAST_PUBLISH_BUDGET.store(
        u64::try_from(outlast.as_millis()).unwrap_or(u64::MAX),
        std::sync::atomic::Ordering::SeqCst,
    );
    let started = std::time::Instant::now();
    loop {
        match attempt() {
            Ok(()) => return Ok(()),
            Err(error) => {
                let failure = classify(error);
                // Only a held destination is worth waiting for; a bad path or a
                // read-only parent is permanent, and waiting would delay the
                // same answer.
                if !matches!(failure, ProjectStorageError::DestinationBusy(_))
                    || started.elapsed() >= outlast
                {
                    return Err(failure);
                }
                std::thread::sleep(backoff);
            }
        }
    }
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
        return Err(replace_failure(path, error));
    }

    sync_parent(parent).map_err(ProjectStorageError::DurabilityUncertain)
}

/// Decides what a failed atomic replace means for the caller.
///
/// One function because a save and a publish are the same operation with the
/// same failure modes, and they used to answer differently: the save named a
/// held destination as [`ProjectStorageError::DestinationBusy`], the publish
/// reduced the identical error to [`ProjectStorageError::Replace`], so an
/// export over a file another program held told the owner to check permissions
/// that were never the problem. The exception is a destination that is a
/// directory: Windows answers that with the same `ERROR_ACCESS_DENIED`, but no
/// amount of waiting frees it, and "close the program holding the file" is then
/// advice that cannot work.
fn replace_failure(destination: &Path, error: io::Error) -> ProjectStorageError {
    if is_busy_replace_error(&error) && !destination.is_dir() {
        ProjectStorageError::DestinationBusy(error)
    } else {
        ProjectStorageError::Replace(error)
    }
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
    ///
    /// Produced by a project save and by publishing a finished export, which are
    /// the same replace over the same kind of lock.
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
            // Says "file", not "project file": the same lock stops a published
            // export, and a person who just tried to export would be sent
            // looking for a project they never opened.
            Self::DestinationBusy(_) => {
                formatter.write_str("the file is open in another program; close it and try again")
            }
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

#[cfg(not(windows))]
fn replace_file(temporary_path: &Path, destination: &Path) -> io::Result<()> {
    or_platform::host().replace_file(temporary_path, destination)
}

/// Legacy Windows replacement kept isolated (unverified-on-host) until a
/// Windows adapter owns `MoveFileExW`; Debian routes through the adapter above.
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

/// How long a caller keeps outlasting a destination another program holds.
///
/// The file layer's window ([`REPLACE_ATTEMPTS`]) is sized for a contended
/// **destination** — one scanner pass over one file. Measured 2026-11-26 on a
/// loaded Windows host, a project file stayed un-replaceable for **3.688 s**,
/// which is a contended **machine**: many writers at once, each getting a slice
/// of the scanner. This budget is twice that measurement, because the number to
/// beat is the worst case observed and not the typical one, and because the
/// actions that spend it are the ones whose failure costs the person work — an
/// edit that could not be saved, or a finished encode that could not be
/// published.
///
/// One budget for both, deliberately: a save and a publish wait on the same
/// `MoveFileExW` against the same kind of lock on the same machine, so two
/// numbers would be two guesses that are free to drift apart. The cost of
/// spending it is a stall, and both callers would rather stall than lose the
/// work.
///
/// It is NOT spent by the autosave: a recovery checkpoint that went away for
/// eight seconds would block the session it exists to protect.
pub const DESTINATION_OUTLAST: std::time::Duration = std::time::Duration::from_millis(8_000);

/// Pause between caller-level outlast attempts.
///
/// Fifty milliseconds is longer than one file-layer window's first backoff and
/// far shorter than the whole 3.688 s stall, so an attempt that succeeds once the
/// holder lets go is noticed within one frame rather than at the end of the
/// budget.
pub const DESTINATION_OUTLAST_BACKOFF: std::time::Duration = std::time::Duration::from_millis(50);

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

/// Whether a failed replacement means the destination is held open elsewhere.
///
/// Ask the active OS adapter first; the isolated legacy Windows branch keeps
/// the two sharing-violation codes until a Windows adapter owns them.
fn is_busy_replace_error(error: &io::Error) -> bool {
    if or_platform::host().replace_failure_is_destination_busy(error) {
        return true;
    }
    #[cfg(windows)]
    {
        error
            .raw_os_error()
            .is_some_and(|code| matches!(code, 5 | 32))
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// The budget the last rename loop was given, in milliseconds, for lanes only.
///
/// A portable test cannot hold a Windows file open, so the waiting itself is
/// proven on the loop. What this observes is the other half: that the shipped
/// publish hands that loop the measured budget rather than zero.
#[cfg(test)]
static LAST_PUBLISH_BUDGET: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Whether a raw rename failure means the destination is held open elsewhere.
///
/// Exposed because a caller that publishes with its own rename — the image
/// sequence writer renames a whole folder, which no single file replace can do —
/// has to reach the same verdict as [`replace_published_file_outlasting`] from
/// the same OS codes. One predicate, so a delivery cannot be retried under one
/// rule and reported under another.
pub fn destination_is_busy(error: &io::Error) -> bool {
    is_busy_replace_error(error)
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

#[cfg(not(windows))]
fn sync_parent(parent: &Path) -> io::Result<()> {
    or_platform::host().sync_parent(parent)
}

#[cfg(windows)]
fn sync_parent(_parent: &Path) -> io::Result<()> {
    // MoveFileExW was called with MOVEFILE_WRITE_THROUGH during replacement.
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        DESTINATION_OUTLAST, ProjectStorageError, REPLACE_ATTEMPTS, create_temporary_file,
        is_transient_replace_failure, outlast_busy_rename, parent_directory, replace_backoff,
        replace_failure, replace_file, replace_published_file, save_project_file_atomic,
    };
    use std::{
        error::Error,
        fs, io,
        path::{Path, PathBuf},
        time::Duration,
    };
    use uuid::Uuid;

    /// A classifier that treats every failure as a held destination.
    ///
    /// The loop takes its classification as an argument, so the lanes drive the
    /// WAIT without borrowing this host's OS codes: on Linux 5 is `EIO`, not
    /// `ERROR_ACCESS_DENIED`, and a lane that used it to mean "held" would be
    /// testing a fiction. Whether a real code is busy is a separate lane below.
    fn held(error: io::Error) -> ProjectStorageError {
        ProjectStorageError::DestinationBusy(error)
    }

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

    /// The budget the SHIPPED publish spends is the measured one.
    ///
    /// The other lanes drive the loop, which leaves the call site unobserved: a
    /// publish that passed `Duration::ZERO` restored the old fail-fast behaviour
    /// and every lane still passed. This drives the real entry point — a rename
    /// that lands, so nothing is held — and reads back the budget it handed over.
    #[test]
    fn the_shipped_publish_spends_the_measured_budget() {
        let directory = TestDirectory::new();
        let source = directory.0.join("staged.mp4");
        let destination = directory.0.join("export.mp4");
        fs::write(&source, b"staged").unwrap();
        replace_published_file(&source, &destination).unwrap();
        assert_eq!(fs::read(&destination).unwrap(), b"staged");
        let spent = super::LAST_PUBLISH_BUDGET.load(std::sync::atomic::Ordering::SeqCst);
        let expected = u64::try_from(DESTINATION_OUTLAST.as_millis()).expect("a budget fits u64");
        assert_eq!(
            spent, expected,
            "the shipped publish must spend the measured budget, not one chosen at the call site"
        );
    }

    /// The budget a publish is given must beat the measured stall, not merely
    /// exist.
    ///
    /// This is the lane the first shape lacked: the loop was proven to outlast a
    /// lock, but nothing proved the shipped publish passed it a budget at all,
    /// so a constant quietly set to zero would have kept every test green while
    /// restoring exactly the behaviour the fix removed.
    #[test]
    fn a_publish_is_given_a_budget_that_beats_the_measured_stall() {
        assert!(
            DESTINATION_OUTLAST >= Duration::from_millis(3_688) * 2,
            "the outlast budget must beat the measured 3.688 s stall with margin"
        );
        // And a zero budget must mean one attempt and no wait, so the fast form
        // still fails fast for a caller with nothing to lose.
        let mut attempts = 0;
        let outcome = outlast_busy_rename(
            || {
                attempts += 1;
                Err(io::Error::from_raw_os_error(5))
            },
            held,
            Duration::ZERO,
            Duration::from_millis(1),
        );
        assert!(matches!(
            outcome.expect_err("a held destination still fails"),
            ProjectStorageError::DestinationBusy(_)
        ));
        assert_eq!(attempts, 1, "a zero budget means one attempt and no wait");
    }

    /// The codes that mean "held elsewhere" are the ones THIS platform uses.
    ///
    /// The first shape of the publish predicate matched 5 and 32 unconditionally,
    /// and its own doc claimed it answered false off Windows. On Linux those are
    /// `EIO` and `EPIPE`: a rename that fails that way is broken, not blocked, and
    /// the publish would have slept eight seconds and then told the owner another
    /// program had the file.
    #[test]
    fn the_busy_codes_belong_to_this_platform() {
        let access_denied = io::Error::from_raw_os_error(5);
        let sharing_violation = io::Error::from_raw_os_error(32);
        #[cfg(windows)]
        {
            assert!(
                super::is_busy_replace_error(&access_denied),
                "ERROR_ACCESS_DENIED is how MoveFileExW reports a held destination"
            );
            assert!(
                super::is_busy_replace_error(&sharing_violation),
                "ERROR_SHARING_VIOLATION is the same condition from another layer"
            );
        }
        #[cfg(not(windows))]
        {
            assert!(
                !super::is_busy_replace_error(&access_denied),
                "5 is EIO here, not a held destination: waiting cannot free it"
            );
            assert!(
                !super::is_busy_replace_error(&sharing_violation),
                "32 is EPIPE here, not a held destination: waiting cannot free it"
            );
        }
        // And a missing path is never busy anywhere.
        assert!(!super::is_busy_replace_error(
            &io::Error::from_raw_os_error(2)
        ));
    }

    /// A publish over a held destination must outlast the lock, not lose the
    /// render behind it.
    ///
    /// `replace_published_file` used to map every rename failure to `Replace`,
    /// so an export whose destination another program held reported
    /// "Access is denied" — advice to check permissions that were never the
    /// problem — and discarded a finished encode instead of waiting. The save
    /// beside it had learned this lesson; the publish had not.
    #[test]
    fn a_publish_outlasts_a_destination_another_program_holds() {
        let mut attempts = 0;
        let outcome = outlast_busy_rename(
            || {
                attempts += 1;
                if attempts < 3 {
                    Err(io::Error::from_raw_os_error(5))
                } else {
                    Ok(())
                }
            },
            held,
            DESTINATION_OUTLAST,
            Duration::from_millis(1),
        );
        assert!(
            outcome.is_ok(),
            "a lock that let go must not lose the finished export"
        );
        assert_eq!(attempts, 3);
    }

    /// A held destination the budget never outlasts must say what happened.
    #[test]
    fn a_publish_that_never_lands_names_the_lock() {
        let mut attempts = 0;
        let outcome = outlast_busy_rename(
            || {
                attempts += 1;
                Err(io::Error::from_raw_os_error(5))
            },
            held,
            Duration::from_millis(20),
            Duration::from_millis(5),
        );
        let failure = outcome.expect_err("a destination held for the whole budget must report");
        assert!(
            matches!(failure, ProjectStorageError::DestinationBusy(_)),
            "a held destination is not a permission problem: got {failure:?}"
        );
        assert!(
            attempts > 1,
            "the budget must be spent trying, not declared up front"
        );
        // And the sentence is one a person can act on, about a file rather than
        // a project the export may never have touched.
        let message = failure.to_string();
        assert!(message.contains("open in another program"), "{message}");
        assert!(!message.contains("project file"), "{message}");
    }

    /// A permanent failure is not worth waiting for, whatever the budget.
    #[test]
    fn a_publish_failure_that_waiting_cannot_fix_is_reported_at_once() {
        let mut attempts = 0;
        let outcome = outlast_busy_rename(
            || {
                attempts += 1;
                Err(io::Error::from_raw_os_error(3))
            },
            |error| replace_failure(Path::new("export.mp4"), error),
            DESTINATION_OUTLAST,
            Duration::from_millis(1),
        );
        assert!(matches!(
            outcome.expect_err("a missing path must fail"),
            ProjectStorageError::Replace(_)
        ));
        assert_eq!(attempts, 1, "only a held destination is worth waiting for");
    }

    /// A destination that is a directory answers the same code and never frees,
    /// so a FILE publish must not offer "close the other program" for it.
    #[test]
    fn a_publish_over_a_directory_is_not_called_a_busy_file() {
        let directory = TestDirectory::new();
        let destination = directory.0.join("frames");
        fs::create_dir(&destination).unwrap();
        let outcome = outlast_busy_rename(
            || Err(io::Error::from_raw_os_error(5)),
            |error| replace_failure(&destination, error),
            Duration::from_millis(20),
            Duration::from_millis(5),
        );
        assert!(
            matches!(
                outcome.expect_err("a directory is never freed by waiting"),
                ProjectStorageError::Replace(_)
            ),
            "waiting cannot free a directory, so the busy advice must not be given"
        );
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
