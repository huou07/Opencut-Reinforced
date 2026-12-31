//! POSIX primitives shared with the Debian adapter, expressed for macOS.
//!
//! Private dirs `0700`, private files `0600`, executable scripts `0755`,
//! `rename(2)` for atomic publish, parent fsync for durability, `kill`/`pgrep`
//! process commands, and the short-runtime-directory rule a Unix socket needs
//! (`sun_path` is 104 bytes on Darwin).

use or_platform::PrivateFileMode;
use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::Path;
use std::process::{Command, Stdio};

pub(crate) fn create_private_dir(path: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.mode(0o700).create(path)
}

pub(crate) fn open_private_file(path: &Path, mode: PrivateFileMode) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).mode(0o600);
    match mode {
        PrivateFileMode::CreateNew => {
            options.create_new(true);
        }
        PrivateFileMode::Truncate => {
            options.create(true).truncate(true);
        }
    }
    options.open(path)
}

pub(crate) fn restrict_private_file(path: &Path) -> io::Result<()> {
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))
}

pub(crate) fn replace_file(source: &Path, destination: &Path) -> io::Result<()> {
    fs::rename(source, destination)
}

pub(crate) fn sync_parent(parent: &Path) -> io::Result<()> {
    File::open(parent)?.sync_all()
}

pub(crate) fn set_executable(path: &Path) -> io::Result<()> {
    fs::set_permissions(path, fs::Permissions::from_mode(0o755))
}

fn signal_status(flag: &str, pid: u32) -> bool {
    Command::new("kill")
        .arg(flag)
        .arg(pid.to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

pub(crate) fn process_is_alive(pid: u32) -> bool {
    signal_status("-0", pid)
}

pub(crate) fn terminate_process(pid: u32) {
    let _ = signal_status("-TERM", pid);
}

pub(crate) fn terminate_child_processes(pid: u32) -> Result<(), String> {
    if let Ok(children) = Command::new("pgrep")
        .args(["-P", &pid.to_string()])
        .output()
    {
        for child in String::from_utf8_lossy(&children.stdout).split_whitespace() {
            let _ = Command::new("kill")
                .arg("-TERM")
                .arg(child)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }
    Ok(())
}

pub(crate) fn kill_process_tree(pid: u32) -> Result<(), String> {
    let _ = terminate_child_processes(pid);
    terminate_process(pid);
    Ok(())
}

// The `sun_path` shortening rule lives in `or_ipc` (driven by
// `PlatformAdapter::socket_runtime_base`), not here: one implementation for
// every Unix target.
