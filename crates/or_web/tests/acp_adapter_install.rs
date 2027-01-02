//! ACP adapter in-place install: the shared installer writes into
//! `<OR_DATA_ROOT>/assistant/adapters/<kind>` without sudo, is idempotent and
//! atomic (a failed `npm install` leaves no half-installed folder), reports the
//! real stderr tail, and makes the harness discoverable on the next status
//! read.
//!
//! Everything runs against a temp `OR_DATA_ROOT` and a fake `npm`/`node` in a
//! fake `HOME` under `/tmp`, so no test touches the network.
//!
//! POSIX-only: the fake `node`/`npm` are `#!/bin/sh` scripts marked executable
//! through `std::os::unix::fs::PermissionsExt`, and the Windows launcher path
//! (a `.cmd` shim) is exercised by `or test windows`. The installer itself is
//! shared, so the Linux and macOS runs cover its install/atomicity/error logic.

#![cfg(unix)]

use or_web::{AssistantService, install_acp_adapter_locked};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

static ENV_LOCK: Mutex<()> = Mutex::new(());

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("or-acp-install-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("temp dir");
    dir
}

struct EnvRestore {
    saved: Vec<(String, Option<std::ffi::OsString>)>,
}

impl EnvRestore {
    fn new(keys: &[&str]) -> Self {
        let saved = keys
            .iter()
            .map(|key| (key.to_string(), std::env::var_os(key)))
            .collect();
        Self { saved }
    }
}

impl Drop for EnvRestore {
    fn drop(&mut self) {
        for (key, value) in &self.saved {
            // SAFETY: every test holds `ENV_LOCK` while it mutates the process
            // environment, and restores the previous values here.
            unsafe {
                match value {
                    Some(value) => std::env::set_var(key, value),
                    None => std::env::remove_var(key),
                }
            }
        }
    }
}

struct HostFixture {
    root: PathBuf,
    data: PathBuf,
    bin: PathBuf,
    log: PathBuf,
}

impl Drop for HostFixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

impl HostFixture {
    /// Lays out a fake host: a FAKE `HOME` whose `~/.local/bin` holds `node` and
    /// `npm` shell scripts (no real npm, no network), an `OR_DATA_ROOT` temp
    /// folder, and a minimal PATH containing only the fake bin plus the system
    /// `sh`/`sed`/`dirname` a POSIX script uses.
    fn new(name: &str, npm_body: &str) -> Self {
        let root = temp_dir(name);
        let home = root.join("home");
        let data = root.join("data");
        let bin = home.join(".local").join("bin");
        fs::create_dir_all(&bin).unwrap();
        fs::create_dir_all(&data).unwrap();
        let log = root.join("npm.log");
        let node = bin.join("node");
        fs::write(&node, b"#!/bin/sh\nexit 0\n").unwrap();
        set_exec(&node);
        let npm = bin.join("npm");
        let body = format!(
            "#!/bin/sh\necho \"argv:$*\" >> \"{}\"\n{}\n",
            log.display(),
            npm_body
        );
        fs::write(&npm, body).unwrap();
        set_exec(&npm);
        // Make node/npm visible only through the fake home: PATH has the fake
        // bin first so the host's real `npm` (if any) is never reached.
        // SAFETY: held by the caller's ENV_LOCK; restored on drop.
        unsafe {
            std::env::set_var("HOME", &home);
            std::env::remove_var("USERPROFILE");
            std::env::set_var("OR_DATA_ROOT", &data);
            std::env::set_var("OR_CACHE_ROOT", root.join("cache"));
            std::env::set_var("PATH", format!("{}:/usr/bin:/bin", bin.display()));
            std::env::remove_var("OR_CLI_PATH");
            std::env::remove_var("OR_DSH_PATH");
            std::env::remove_var("OR_CODEX_ACP_PATH");
            std::env::remove_var("OR_CLAUDE_CODE_ACP_PATH");
            std::env::remove_var("OR_OPENCODE_PATH");
            std::env::remove_var("OR_ANTIGRAVITY_PATH");
            std::env::remove_var("OR_PI_ACP_PATH");
        }
        // The fixture's `bin` is on PATH as well as in the harness search dirs.
        Self {
            root,
            data,
            bin,
            log,
        }
    }

    fn adapters_root(&self) -> PathBuf {
        self.data.join("assistant").join("adapters")
    }

    fn npm_log(&self) -> String {
        fs::read_to_string(&self.log).unwrap_or_default()
    }
}

fn set_exec(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let mut perms = fs::metadata(path).unwrap().permissions();
    perms.set_mode(0o755);
    fs::set_permissions(path, perms).unwrap();
}

/// Writes a fake npm that creates a plausible `node_modules/.bin/<cmd>` shim
/// under the `--prefix` it is handed (the same layout a real `npm install`
/// writes) when `mode` is `"ok"`, or exits with a canned stderr when `"fail"`.
const NPM_OK: &str = r#"
prefix=""
prev=""
for arg in "$@"; do
  if [ "$prev" = "--prefix" ]; then prefix="$arg"; fi
  prev="$arg"
done
mkdir -p "$prefix/node_modules/.bin"
mkdir -p "$prefix/node_modules/codex-acp/dist"
printf '#!/bin/sh\nexit 0\n' > "$prefix/node_modules/codex-acp/dist/index.js"
printf '#!/bin/sh\nexit 0\n' > "$prefix/node_modules/.bin/codex-acp"
chmod +x "$prefix/node_modules/.bin/codex-acp"
printf '#!/bin/sh\nexit 0\n' > "$prefix/node_modules/.bin/claude-code-acp"
chmod +x "$prefix/node_modules/.bin/claude-code-acp"
printf '#!/bin/sh\nexit 0\n' > "$prefix/node_modules/.bin/pi-acp"
chmod +x "$prefix/node_modules/.bin/pi-acp"
exit 0
"#;

/// A launcher-window PATH (Finder: `/usr/bin:/bin`) has `node` in the same
/// folder as `npm` (Homebrew), not on PATH. The npm script's `#!/usr/bin/env
/// node` must still resolve: the installer puts the node/npm folders first on
/// the child's PATH.
const NPM_NEEDS_NODE_ON_PATH: &str = r#"
prefix=""
prev=""
for arg in "$@"; do
  if [ "$prev" = "--prefix" ]; then prefix="$arg"; fi
  prev="$arg"
done
here="$(cd "$(dirname "$0")" && pwd)"
found="$(command -v node 2>/dev/null || true)"
found_dir="$(cd "$(dirname "$found")" 2>/dev/null && pwd || true)"
if [ "$found_dir" != "$here" ]; then
  echo "env: node: No such file or directory (node dir=$found_dir, want=$here, PATH=$PATH)" >&2
  exit 127
fi
mkdir -p "$prefix/node_modules/.bin"
printf '#!/bin/sh\nexit 0\n' > "$prefix/node_modules/.bin/codex-acp"
chmod +x "$prefix/node_modules/.bin/codex-acp"
exit 0
"#;

const NPM_FAIL: &str = r#"
echo "npm ERR! network request to https://registry.npmjs.org/@zed-industries%2fcodex-acp failed, reason: getaddrinfo ENOTFOUND registry.npmjs.org" >&2
exit 1
"#;

const NPM_NO_LAUNCHER: &str = r#"
prefix=""
prev=""
for arg in "$@"; do
  if [ "$prev" = "--prefix" ]; then prefix="$arg"; fi
  prev="$arg"
done
# A package that installed but wrote no `.bin` launcher OR searches for.
mkdir -p "$prefix/node_modules/codex-acp"
exit 0
"#;

#[rustfmt::skip]
const ENV_KEYS: &[&str] = &[
    "HOME", "USERPROFILE", "OR_DATA_ROOT", "OR_CACHE_ROOT", "PATH",
    "OR_CLI_PATH", "OR_DSH_PATH", "OR_CODEX_ACP_PATH", "OR_CLAUDE_CODE_ACP_PATH",
    "OR_OPENCODE_PATH", "OR_ANTIGRAVITY_PATH", "OR_PI_ACP_PATH",
];

#[test]
fn installs_the_adapter_into_app_data_root_and_is_idempotent() {
    let _lock = ENV_LOCK.lock().unwrap_or_else(|poison| poison.into_inner());
    let _restore = EnvRestore::new(ENV_KEYS);
    let fixture = HostFixture::new("codex-ok", NPM_OK);

    let first = install_acp_adapter_locked("codex").expect("the fake npm succeeds");
    assert_eq!(first["kind"], "codex");
    assert_eq!(first["reinstalled"], false);
    let directory = fixture.adapters_root().join("codex");
    assert!(
        directory.join("node_modules/.bin/codex-acp").is_file(),
        "the package landed in <OR_DATA_ROOT>/assistant/adapters/codex: {first}"
    );
    assert!(
        directory.join("package.json").is_file(),
        "the staged manifest came with it: {first}"
    );
    // The shared bin folder has the launcher the harness discovery searches
    // first, and it resolves to the installed package's launcher.
    let linked = fixture.adapters_root().join("bin").join("codex-acp");
    assert!(
        linked.exists(),
        "the shared bin launcher exists: {linked:?}"
    );
    // No staging leftovers remain under adapters_root.
    let leftovers: Vec<_> = fs::read_dir(fixture.adapters_root())
        .unwrap()
        .filter_map(Result::ok)
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with(".staging-"))
        .collect();
    assert!(
        leftovers.is_empty(),
        "no half-installed staging: {leftovers:?}"
    );

    // Idempotent: a second call reuses the good install and never runs npm again.
    let log_before = fixture.npm_log();
    let second = install_acp_adapter_locked("codex").expect("idempotent");
    assert_eq!(second["reinstalled"], false);
    assert_eq!(
        fixture.npm_log(),
        log_before,
        "an already-installed adapter must not run npm a second time"
    );
}

#[test]
fn npm_runs_with_the_node_folder_on_path_under_a_minimal_launcher_path() {
    let _lock = ENV_LOCK.lock().unwrap_or_else(|poison| poison.into_inner());
    let _restore = EnvRestore::new(ENV_KEYS);
    let fixture = HostFixture::new("node-on-path", NPM_NEEDS_NODE_ON_PATH);
    // A Finder-style PATH does not include the fixture bin (or Homebrew):
    // `node` is only found through the harness/tool search directories and must
    // be on the npm child's PATH for its `#!/usr/bin/env node` shebang.
    // SAFETY: held under ENV_LOCK.
    unsafe {
        std::env::set_var("PATH", "/usr/bin:/bin");
    }
    let installed =
        install_acp_adapter_locked("codex").expect("npm resolves node via the augmented PATH");
    assert_eq!(installed["installed"], true, "{installed}");
    assert!(
        fixture
            .adapters_root()
            .join("codex/node_modules/.bin/codex-acp")
            .is_file()
    );
}

#[test]
fn a_failed_npm_install_reports_its_stderr_and_leaves_no_folder() {
    let _lock = ENV_LOCK.lock().unwrap_or_else(|poison| poison.into_inner());
    let _restore = EnvRestore::new(ENV_KEYS);
    let fixture = HostFixture::new("codex-fail", NPM_FAIL);

    let error = install_acp_adapter_locked("codex").expect_err("network failure fails");
    let message = error.message();
    assert_eq!(error.code(), "ASSISTANT_ADAPTER_INSTALL_FAILED");
    assert!(
        message.contains("ENOTFOUND registry.npmjs.org"),
        "the real npm stderr must reach the caller: {message}"
    );
    let directory = fixture.adapters_root().join("codex");
    assert!(
        !directory.exists(),
        "a failed install leaves no folder behind: {directory:?}"
    );
    let leftovers: Vec<_> = fs::read_dir(fixture.adapters_root())
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .filter(|name| name.starts_with(".staging-"))
                .collect()
        })
        .unwrap_or_default();
    assert!(
        leftovers.is_empty(),
        "staging cleaned up on failure: {leftovers:?}"
    );
}

#[test]
fn a_package_with_no_launcher_fails_cleanly_and_keeps_no_partial_folder() {
    let _lock = ENV_LOCK.lock().unwrap_or_else(|poison| poison.into_inner());
    let _restore = EnvRestore::new(ENV_KEYS);
    let fixture = HostFixture::new("codex-no-launcher", NPM_NO_LAUNCHER);

    let error = install_acp_adapter_locked("codex").expect_err("no launcher is a failure");
    assert_eq!(error.code(), "ASSISTANT_ADAPTER_LAUNCHER_MISSING");
    assert!(
        error.message().contains("codex-acp"),
        "the message names the missing launcher: {}",
        error.message()
    );
    assert!(!fixture.adapters_root().join("codex").exists());
}

#[test]
fn a_missing_npm_reports_the_tool_name_and_hint() {
    let _lock = ENV_LOCK.lock().unwrap_or_else(|poison| poison.into_inner());
    let _restore = EnvRestore::new(ENV_KEYS);
    let fixture = HostFixture::new("no-npm", "#!/bin/sh\nexit 0\n");
    // Remove the fake npm so the installer cannot find one; keep node so the
    // failure names npm specifically.
    fs::remove_file(fixture.bin.join("npm")).unwrap();
    // Hide any real npm the adapter's program_search_directories might find by
    // making PATH the fake bin only (no /usr/bin npm); the host's real npm lives
    // in package-manager folders the adapter does not add on Linux.
    // SAFETY: held under ENV_LOCK.
    unsafe {
        std::env::set_var("PATH", format!("{}", fixture.bin.display()));
    }

    let error = install_acp_adapter_locked("codex").expect_err("npm is missing");
    // Either npm or node may be the first missing tool depending on the host's
    // program_search_directories; the failure must name one of them with a hint.
    let text = format!("{} {}", error.code(), error.message());
    assert!(
        error.code() == "ASSISTANT_ADAPTER_NPM_MISSING"
            || error.code() == "ASSISTANT_ADAPTER_NODE_MISSING",
        "a missing tool is a clear error: {text}"
    );
    assert!(
        text.contains("Install Node.js") || text.contains("npm ships"),
        "the message tells the person how to fix it: {text}"
    );
    assert!(!fixture.adapters_root().join("codex").exists());
}

#[test]
fn an_unknown_harness_kind_has_no_installer() {
    let _lock = ENV_LOCK.lock().unwrap_or_else(|poison| poison.into_inner());
    let _restore = EnvRestore::new(ENV_KEYS);
    let _fixture = HostFixture::new("unknown-kind", NPM_OK);
    let error = install_acp_adapter_locked("opencode").expect_err("opencode is not installable");
    assert_eq!(error.code(), "ASSISTANT_ADAPTER_UNKNOWN");
    assert!(error.message().contains("opencode"));
}

#[test]
fn after_install_the_status_row_is_available_from_the_managed_folder() {
    let _lock = ENV_LOCK.lock().unwrap_or_else(|poison| poison.into_inner());
    let _restore = EnvRestore::new(ENV_KEYS);
    let _fixture = HostFixture::new("status-after-install", NPM_OK);

    let service = AssistantService::new();
    let before = service.status(None);
    let codex_before = before["harnesses"]
        .as_array()
        .expect("harnesses")
        .iter()
        .find(|row| row["kind"] == "codex")
        .cloned()
        .expect("codex row");
    assert_eq!(
        codex_before["available"], false,
        "before install: {codex_before}"
    );
    assert_eq!(codex_before["acp_installable"], true, "{codex_before}");
    assert_eq!(
        codex_before["acp_install"]["package"], "@agentclientprotocol/codex-acp",
        "{codex_before}"
    );

    install_acp_adapter_locked("codex").expect("install succeeds");

    let after = service.status(None);
    let codex_after = after["harnesses"]
        .as_array()
        .expect("harnesses")
        .iter()
        .find(|row| row["kind"] == "codex")
        .cloned()
        .expect("codex row");
    assert_eq!(
        codex_after["available"], true,
        "the adapter installed in OR's folder must be found next status read: {codex_after}"
    );
    let path = codex_after["path"].as_str().unwrap_or("");
    assert!(
        path.contains("assistant/adapters/bin/codex-acp"),
        "the managed bin folder wins: {codex_after}"
    );
    assert_eq!(codex_after["missing_adapter"], false, "{codex_after}");
}

#[test]
fn the_install_route_connects_in_one_step_even_when_the_connect_fails() {
    let _lock = ENV_LOCK.lock().unwrap_or_else(|poison| poison.into_inner());
    let _restore = EnvRestore::new(ENV_KEYS);
    let _fixture = HostFixture::new("install-and-connect", NPM_OK);

    let service = AssistantService::new();
    // Installed and connect attempted: the fake launcher exits 0 without
    // speaking ACP, so connect fails — the answer must still carry the install
    // result and a `connect_error`, never hide the install.
    let answer = service.install_adapter(None, "codex", true);
    assert_eq!(answer["ok"], true, "{answer}");
    assert_eq!(answer["kind"], "codex");
    assert_eq!(answer["installed"]["installed"], true, "{answer}");
    assert_eq!(answer["connected"], false, "{answer}");
    assert!(
        answer["connect_error"]["code"].as_str().is_some(),
        "the connect failure is reported beside the successful install: {answer}"
    );
}
