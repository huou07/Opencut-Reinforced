//! Windows filesystem, process and loader primitives for `or_os_adapter_winx86`.
//!
//! Everything here is compiled only for `x86_64-pc-windows-msvc`; on other
//! targets the functions are inert stubs so the crate can be compiled by a
//! workspace-wide `cargo test` on Linux/macOS (the adapter is never installed
//! there). The behaviour is the one the previous `#[cfg(windows)]` branches in
//! `or_core`, `or_ipc` and `or_tools` earned over years of use, moved behind the
//! `PlatformAdapter` contract:
//!
//! - 0700/0600 privacy is the owner-only SDDL DACL (`or_platform::windows_acl`),
//!   not POSIX mode bits;
//! - atomic publish is `MoveFileExW(REPLACE_EXISTING | WRITE_THROUGH)` with a
//!   retry loop for ERROR_ACCESS_DENIED (5) / ERROR_SHARING_VIOLATION (32)
//!   reported while Defender, the indexer or an Explorer preview holds the
//!   destination;
//! - long paths get the `\\?\` extended-length prefix past `MAX_PATH` (260)
//!   because `longPathAware` in the manifest is inert unless the machine's
//!   `LongPathsEnabled` policy is 1, which is not the default;
//! - child helpers/harnesses run in a Job Object with
//!   `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` and `CREATE_NO_WINDOW`, so closing the
//!   app cannot leave an orphan and no console window flashes.

use or_platform::PrivateFileMode;
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};

#[cfg(all(windows, target_arch = "x86_64"))]
mod real;
#[cfg(not(all(windows, target_arch = "x86_64")))]
mod stub;

#[cfg(all(windows, target_arch = "x86_64"))]
use real as imp;
#[cfg(not(all(windows, target_arch = "x86_64")))]
use stub as imp;

pub(crate) fn create_private_dir(path: &Path) -> io::Result<()> {
    imp::create_private_dir(&extended(path))
}

pub(crate) fn open_private_file(path: &Path, mode: PrivateFileMode) -> io::Result<File> {
    imp::open_private_file(&extended(path), mode)
}

pub(crate) fn restrict_private_file(path: &Path) -> io::Result<()> {
    imp::restrict_private_file(&extended(path))
}

pub(crate) fn replace_file(source: &Path, destination: &Path) -> io::Result<()> {
    imp::replace_file(&extended(source), &extended(destination))
}

pub(crate) fn sync_parent(_parent: &Path) -> io::Result<()> {
    // `MoveFileExW` was called with `MOVEFILE_WRITE_THROUGH`: the rename's
    // metadata is flushed before the call returns.
    Ok(())
}

pub(crate) fn set_executable(path: &Path) -> io::Result<()> {
    // NTFS has no executable mode bit; `.exe`/`.cmd` run by extension.
    if path.is_file() {
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::NotFound,
            "the file does not exist",
        ))
    }
}

pub(crate) fn process_is_alive(pid: u32) -> bool {
    imp::process_is_alive(pid)
}

pub(crate) fn terminate_process(pid: u32) {
    let _ = imp::terminate_process(pid);
}

pub(crate) fn terminate_child_processes(pid: u32) -> Result<(), String> {
    imp::terminate_child_processes(pid)
}

pub(crate) fn kill_process_tree(pid: u32) -> Result<(), String> {
    imp::kill_process_tree(pid)
}

pub(crate) fn loaded_library_path(needle: &str) -> Option<String> {
    imp::loaded_library_path(needle)
}

pub(crate) fn available_space(path: &Path) -> Option<u64> {
    imp::available_space(&extended(path))
}

/// Total and free bytes of the volume holding `path`.
pub(crate) fn disk_usage(path: &Path) -> Option<(u64, u64)> {
    imp::disk_usage(&extended(path))
}

pub(crate) fn vpn_addresses() -> Vec<std::net::Ipv4Addr> {
    imp::vpn_addresses()
}

pub(crate) fn memory_bytes() -> u64 {
    imp::memory_bytes()
}

pub(crate) fn core_counts() -> (Option<u32>, Option<u32>, Option<u32>, Option<u32>) {
    imp::core_counts()
}

pub(crate) fn os_version() -> (String, u32) {
    imp::os_version()
}

/// Both DirectML prerequisites for this process: the system `DirectML.dll`
/// loads and DXGI reports a non-software hardware adapter. The shared `ort`
/// builder still guards session creation and inference with a CPU fallback.
pub(crate) fn directml_ready() -> bool {
    imp::directml_ready()
}

/// `\\?\` extended-length form for paths that would exceed `MAX_PATH` (260)
/// and are absolute (`C:\…` or `\\server\share\…`), as Windows itself expects
/// after the manifest's `longPathAware` flag is ignored on a machine whose
/// `LongPathsEnabled` policy is 0 (the Windows 11 default).
pub fn extended(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    if text.starts_with(r"\\?\") || text.len() < 250 || !path.is_absolute() {
        return path.to_path_buf();
    }
    if let Some(rest) = text.strip_prefix(r"\\") {
        return PathBuf::from(format!(r"\\?\UNC\{rest}"));
    }
    PathBuf::from(format!(r"\\?\{text}"))
}

/// Configure a `Command` child for the host's no-window, own-process-group
/// rule before spawning (called by `WinX86Adapter::configure_child_process`).
pub fn apply_child_creation_flags(command: &mut Command) {
    imp::apply_creation_flags(command);
}

/// Appends a shell command line verbatim on Windows (`cmd.exe /c` needs its
/// quotes unescaped); on the non-Windows stub this is a plain `arg`.
pub fn append_raw_shell_command_line(command: &mut Command, command_line: &str) {
    imp::append_raw_shell_command_line(command, command_line);
}

/// Spawn a helper/harness child under `CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP`
/// and place it in a per-child Job Object with
/// `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`; the job handle is retained until the
/// child exits or the process dies, so closing `or_app.exe` kills the whole
/// child tree.
pub fn spawn_child(command: &mut Command) -> io::Result<Child> {
    imp::spawn_child_in_job(command)
}

/// Spawn a process that must outlive the app (the self-updater installer):
/// no Job Object, no `KILL_ON_JOB_CLOSE` — closing the app to let Setup replace
/// its own files must not kill Setup.
pub fn spawn_detached(command: &mut Command) -> io::Result<Child> {
    imp::spawn_detached(command)
}
