//! Inert non-Windows stubs so the crate compiles in workspace-wide tests.
use super::*;
use std::net::Ipv4Addr;
pub(super) fn create_private_dir(path: &Path) -> io::Result<()> {
    std::fs::create_dir(path)
}

pub(super) fn open_private_file(path: &Path, mode: PrivateFileMode) -> io::Result<File> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true);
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

pub(super) fn restrict_private_file(_path: &Path) -> io::Result<()> {
    Ok(())
}

pub(super) fn replace_file(source: &Path, destination: &Path) -> io::Result<()> {
    std::fs::rename(source, destination)
}

pub(super) fn process_is_alive(_pid: u32) -> bool {
    false
}

pub(super) fn terminate_process(_pid: u32) -> io::Result<()> {
    Ok(())
}

pub(super) fn terminate_child_processes(_pid: u32) -> Result<(), String> {
    Ok(())
}

pub(super) fn kill_process_tree(_pid: u32) -> Result<(), String> {
    Ok(())
}

pub(super) fn loaded_library_path(_needle: &str) -> Option<String> {
    None
}

pub(super) fn available_space(_path: &Path) -> Option<u64> {
    None
}

pub(super) fn disk_usage(_path: &Path) -> Option<(u64, u64)> {
    None
}

pub(super) fn vpn_addresses() -> Vec<Ipv4Addr> {
    Vec::new()
}

pub(super) fn memory_bytes() -> u64 {
    0
}

pub(super) fn core_counts() -> (Option<u32>, Option<u32>, Option<u32>, Option<u32>) {
    (None, None, None, None)
}

pub(super) fn os_version() -> (String, u32) {
    (String::new(), 0)
}

pub(super) fn apply_creation_flags(_command: &mut Command) {}

pub(super) fn spawn_child_in_job(command: &mut Command) -> io::Result<Child> {
    command.spawn()
}

pub(super) fn spawn_detached(command: &mut Command) -> io::Result<Child> {
    command.spawn()
}

pub(crate) fn directml_ready() -> bool {
    false
}

pub(crate) fn append_raw_shell_command_line(
    command: &mut std::process::Command,
    command_line: &str,
) {
    command.arg(command_line);
}
