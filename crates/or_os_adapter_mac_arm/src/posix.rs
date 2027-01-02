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
    kill_process_group(pid);
    let _ = terminate_child_processes(pid);
    terminate_process(pid);
    Ok(())
}

/// Runs a child in its own process group so the whole tree (a harness wrapper
/// and the node/worker process it spawns) can be signalled as one unit.
///
/// `CommandExt::process_group(0)` calls `setpgid(0, 0)` in the child before
/// exec: the child's pgid becomes its own pid. The ACP harness and every child
/// it forks share that group, which `kill_process_group` reaps on disconnect
/// and on a SIGTERM request — otherwise a harness that ignores stdin EOF would
/// survive its parent as an orphan.
pub(crate) fn configure_child_process(command: &mut Command) {
    use std::os::unix::process::CommandExt;
    command.process_group(0);
}

/// Sends SIGTERM to every process in the process group led by `pid`.
fn signal_group_status(flag: &str, pid: u32) -> bool {
    Command::new("kill")
        .arg(flag)
        .arg(format!("-{pid}"))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

/// Stops a child that was spawned through `configure_child_process` (its own
/// process group): the whole group is signalled and the leader terminated.
pub(crate) fn kill_process_group(pid: u32) {
    let _ = signal_group_status("-TERM", pid);
    terminate_process(pid);
}

/// Installs a SIGTERM handler that runs `hook` once on a watcher thread and
/// then lets the process exit (exit status 0, the graceful convention).
///
/// A POSIX signal handler may only do async-signal-safe work, so the handler
/// itself only stores an atomic flag; the watcher thread polls it (50 ms),
/// invokes the hook, and calls `exit(0)`. `SIGINT` shares the same path.
pub(crate) fn install_terminate_hook(hook: Box<dyn Fn() + Send + 'static>) -> bool {
    use std::sync::Mutex;
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    static REQUESTED: AtomicBool = AtomicBool::new(false);
    type Hook = Box<dyn Fn() + Send + 'static>;
    static HOOK: OnceLock<Mutex<Option<Hook>>> = OnceLock::new();
    static INSTALLED: AtomicBool = AtomicBool::new(false);

    // SAFETY: `signal` installs a plain `extern "C"` function pointer for the
    // two standard POSIX termination signals; the handler only stores an
    // atomic bool.
    unsafe extern "C" {
        fn signal(sig: i32, handler: extern "C" fn(i32)) -> usize;
    }
    const SIGTERM: i32 = 15;
    const SIGINT: i32 = 2;
    extern "C" fn on_terminate(_signal: i32) {
        REQUESTED.store(true, Ordering::SeqCst);
    }
    if INSTALLED.swap(true, Ordering::SeqCst) {
        return false;
    }
    let _ = HOOK.set(Mutex::new(Some(hook)));
    // SAFETY: the handler has the C signature `fn(i32)` and does only an
    // atomic store; the SIGTERM/SIGINT constants are the POSIX values.
    unsafe {
        signal(SIGTERM, on_terminate);
        signal(SIGINT, on_terminate);
    }
    std::thread::spawn(move || {
        loop {
            if REQUESTED.load(Ordering::SeqCst) {
                let hook = HOOK
                    .get()
                    .and_then(|slot| slot.lock().ok().and_then(|mut guard| guard.take()));
                if let Some(hook) = hook {
                    hook();
                }
                std::process::exit(0);
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    });
    true
}

// The `sun_path` shortening rule lives in `or_ipc` (driven by
// `PlatformAdapter::socket_runtime_base`), not here: one implementation for
// every Unix target.
