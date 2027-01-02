//! ACP harness detection, spawn and prompt round trip under a Finder-like PATH.
//!
//! A macOS app launched from Finder inherits `/usr/bin:/bin:/usr/sbin:/sbin`
//! (no shell profile, no Homebrew, no per-user bin). Its Assistant must still
//! find a harness installed in a per-user or package-manager directory, spawn
//! it with a PATH that includes that directory (a `#!/usr/bin/env node` shim
//! needs `node` on PATH), and carry one prompt through the ACP JSON-RPC loop.
//!
//! These checks drive the same public `AssistantService` the desktop bridge and
//! the embedded web server share, with a fake ACP harness in a temporary home:
//! nothing here is macOS-only, so a Linux runner exercises the same code path.

use or_web::{AssistantService, resolve_web_bind_addresses};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Every test in this file changes the process environment (HOME, PATH, ...).
static ENV_LOCK: Mutex<()> = Mutex::new(());

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("or-acp-test-{name}-{}", std::process::id()));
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

/// A minimal ACP harness: answers `initialize`, `session/new` and
/// `session/prompt` over line-delimited JSON-RPC on stdio. `mode` selects a
/// behaviour: `ok` answers every request; `fail` exits immediately with a
/// stderr message (the spawn-failure case the panel must report).
#[cfg(unix)]
fn fake_harness(home: &Path, name: &str, mode: &str) -> PathBuf {
    let dir = home.join(".local").join("bin");
    fs::create_dir_all(&dir).expect("harness dir");
    let path = dir.join(name);
    let body = if mode == "fail" {
        "#!/bin/sh\necho 'fake harness: model runtime missing' >&2\nexit 3\n".to_owned()
    } else {
        r#"#!/bin/sh
while IFS= read -r line; do
  id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9][0-9]*\).*/\1/p')
  case "$line" in
    *'"method":"initialize"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"protocolVersion":1,"agentInfo":{"name":"fake-acp","version":"0.0.1"},"agentCapabilities":{},"authMethods":[]}}\n' "$id" ;;
    *'"method":"session/new"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"sessionId":"fake-session-1"}}\n' "$id" ;;
    *'"method":"session/prompt"'*)
      printf '{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"fake-session-1","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"pong"}}}}\n'
      printf '{"jsonrpc":"2.0","id":%s,"result":{"stopReason":"end_turn"}}\n' "$id" ;;
  esac
done
"#
        .to_owned()
    };
    fs::write(&path, body).expect("fake harness written");
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("executable");
    path
}

#[cfg(unix)]
fn minimal_env(home: &Path, data: &Path) {
    // SAFETY: the caller holds `ENV_LOCK`; values are restored on drop.
    unsafe {
        std::env::set_var("HOME", home);
        std::env::set_var("OR_DATA_ROOT", data.join("data"));
        std::env::set_var("OR_CACHE_ROOT", data.join("cache"));
        // Finder's PATH: no Homebrew, no per-user bin.
        std::env::set_var("PATH", "/usr/bin:/bin:/usr/sbin:/sbin");
        std::env::remove_var("OR_WEB_BIND");
    }
}

#[cfg(unix)]
#[test]
fn a_fake_acp_harness_is_found_spawned_and_answers_a_prompt_under_finders_path() {
    let _lock = ENV_LOCK.lock().unwrap_or_else(|poison| poison.into_inner());
    let _restore = EnvRestore::new(&[
        "HOME",
        "PATH",
        "OR_DATA_ROOT",
        "OR_CACHE_ROOT",
        "OR_CLI_PATH",
        "OR_WEB_BIND",
    ]);
    let root = temp_dir("roundtrip");
    let home = root.join("home");
    fs::create_dir_all(&home).unwrap();
    minimal_env(&home, &root);
    // The harness lives in ~/.local/bin, which is NOT on the minimal PATH: the
    // adapter's search directories must find it, not PATH.
    fake_harness(&home, "pi-acp", "ok");
    // `find_or_cli` only checks that the file exists; a stub keeps the test
    // independent of a built `or` binary.
    let or_stub = root.join("or-stub");
    fs::write(&or_stub, b"#!/bin/sh\nexit 0\n").unwrap();
    // SAFETY: holds ENV_LOCK.
    unsafe {
        std::env::set_var("OR_CLI_PATH", &or_stub);
    }

    let service = AssistantService::new();
    let status = service.status(None);
    let pi = status["harnesses"]
        .as_array()
        .expect("harnesses")
        .iter()
        .find(|row| row["kind"] == "pi")
        .cloned()
        .expect("pi row");
    assert_eq!(
        pi["available"], true,
        "pi-acp in ~/.local/bin must be detected with Finder's PATH: {pi}"
    );
    assert!(
        pi["path"]
            .as_str()
            .is_some_and(|path| path.ends_with("/.local/bin/pi-acp")),
        "{pi}"
    );

    let connected = service.connect(None, Some("pi"), None).expect("connect");
    assert_eq!(connected["agent_info"]["name"], "fake-acp");
    assert_eq!(connected["active_session_id"], "fake-session-1");

    let answer = service
        .prompt(None, "hello from the test", None)
        .expect("prompt reaches the harness and returns its turn");
    assert_eq!(answer["ok"], true, "{answer}");
    assert_eq!(answer["result"]["stopReason"], "end_turn", "{answer}");
    let _ = service.disconnect();
    let _ = fs::remove_dir_all(&root);
}

#[cfg(unix)]
#[test]
fn a_harness_that_exits_at_start_reports_its_own_stderr_not_a_generic_failure() {
    let _lock = ENV_LOCK.lock().unwrap_or_else(|poison| poison.into_inner());
    let _restore = EnvRestore::new(&[
        "HOME",
        "PATH",
        "OR_DATA_ROOT",
        "OR_CACHE_ROOT",
        "OR_CLI_PATH",
        "OR_WEB_BIND",
    ]);
    let root = temp_dir("spawn-fail");
    let home = root.join("home");
    fs::create_dir_all(&home).unwrap();
    minimal_env(&home, &root);
    fake_harness(&home, "pi-acp", "fail");
    let or_stub = root.join("or-stub");
    fs::write(&or_stub, b"#!/bin/sh\nexit 0\n").unwrap();
    // SAFETY: holds ENV_LOCK.
    unsafe {
        std::env::set_var("OR_CLI_PATH", &or_stub);
    }
    let service = AssistantService::new();
    let failure = service
        .connect(None, Some("pi"), None)
        .expect_err("a harness that exits before initialize must fail to connect");
    let text = format!("{} {}", failure.code, failure.message);
    assert!(
        text.contains("fake harness: model runtime missing"),
        "the real stderr must reach the message, not a generic failure: {text}"
    );
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn wildcard_binds_are_always_refused_and_the_auto_literal_means_unset() {
    assert!(resolve_web_bind_addresses("0.0.0.0").is_err());
    assert!(resolve_web_bind_addresses("::").is_err());
    assert!(resolve_web_bind_addresses("127.0.0.1,0.0.0.0").is_err());
    // Any address that is neither loopback nor an address of a named VPN
    // interface on THIS host is refused, even when typed explicitly: LAN,
    // public, link-local and range addresses are all outside the policy.
    let vpn = or_web::vpn_ipv4_addresses();
    for address in [
        "192.168.1.7",
        "10.0.0.5",
        "172.16.4.2",
        "8.8.8.8",
        "169.254.1.1",
        "127.0.0.1,192.168.1.7",
    ] {
        assert!(
            !vpn.iter()
                .any(|ip| address.split(',').any(|part| part.trim() == ip.to_string())),
            "the test address {address} must not be a live VPN address on this host"
        );
        assert!(
            resolve_web_bind_addresses(address).is_err(),
            "{address} must be refused by the bind policy"
        );
    }
    // Loopback IPv6 is permitted.
    assert_eq!(
        resolve_web_bind_addresses("::1").unwrap(),
        vec![std::net::IpAddr::V6(std::net::Ipv6Addr::LOCALHOST)]
    );
    // A named VPN interface address of this host is the only non-loopback bind.
    for address in &vpn {
        assert_eq!(
            resolve_web_bind_addresses(&address.to_string()).unwrap(),
            vec![*address]
        );
    }
    let auto = resolve_web_bind_addresses("auto").expect("auto resolves");
    assert!(auto.contains(&std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST)));
    for address in auto {
        let text = address.to_string();
        assert!(
            address.is_loopback()
                || !(text.starts_with("192.168.")
                    || text.starts_with("10.0.")
                    || text.starts_with("172.16.")),
            "auto bind must never select a LAN address: {text}"
        );
    }
    let explicit = resolve_web_bind_addresses("127.0.0.1").expect("loopback");
    assert_eq!(
        explicit,
        vec![std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST)]
    );
}
