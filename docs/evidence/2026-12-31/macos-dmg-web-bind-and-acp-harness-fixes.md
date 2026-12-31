# macOS `.dmg` 0.1.33 — Web Remote LAN exposure, ACP harness not detected, prompt not sent

**Date:** 2026-12-31 (afternoon)
**Host:** MacBook Air, Apple M5, macOS 27.2.1 (`ssh mac`), binary from `Opencut-Reinforced-0.1.33-arm64.dmg` copied to `/tmp`; `PATH=/usr/bin:/bin:/usr/sbin:/sbin` for every runtime check (Finder's environment); `OR_DATA_ROOT`/`OR_CACHE_ROOT` under `/tmp`.

Three reports from the shipped `.dmg`: the Web Remote exposes a network port, the
Assistant finds no ACP harness, and a prompt cannot be sent.

## 1. Web Remote bound beyond loopback

`or_os_adapter_mac_arm::probe::vpn_ipv4_addresses_in` accepted every `utun*`
interface as a VPN. On this Mac `utun4` carried a WireGuard address `10.8.0.3`
next to system tunnels `utun0-3`, so `default_web_bind_addresses()` returned
`127.0.0.1` + `10.8.0.3` and the `auto` bind (app launch / project open) could
add it; the `reachable_address` label and the Settings "Also reachable on"
list (Dart `NetworkInterface.list`, which also included `en0` LAN addresses and
the text "Listen on every interface") advertised LAN/VPN addresses.
`OR_WEB_BIND=auto` was also parsed as an address (error).

Fix:
- macOS `vpn_ipv4_addresses_in` no longer accepts `utun*` (only explicitly named
  `wg*`/`tun*`/`tailscale*`/`zt*`/`ipsec*`), and skips multicast/link-local/
  broadcast addresses.
- `or_web::resolve_web_bind_addresses`: wildcard (`0.0.0.0`, `::`) is always
  refused — `OR_WEB_ALLOW_INSECURE_LAN_BIND` opt-in removed; a literal `auto`
  in `OR_WEB_BIND` is treated as unset.
- The Settings panel lists only named VPN interfaces as alternate addresses and
  says the surface listens on `127.0.0.1` and named VPN interfaces only.

After (new `.dmg`, headless `--headless-web` and the Finder-launched desktop app
with minimal `PATH`): `lsof -nP -iTCP -sTCP:LISTEN` shows only
`127.0.0.1:8737` / `127.0.0.1:18770`. `OR_WEB_BIND=0.0.0.0` is refused
(`could not listen on 0.0.0.0:…`), `OR_WEB_BIND=auto` binds `127.0.0.1`.
`OR_WEB_BIND=<explicit address>` remains the deliberate operator opt-in.

## 2. ACP harness not detected on macOS

The bundle sanitiser (`sanitize_bundle_paths.py`) rewrote the code constants
`/opt/homebrew` → `/build/hmbrew`, `/usr/local` → `/build/loc` and
`Library/Caches` → `Library/Cachxx` in the Mach-O string region of
`or_app_bridge`. The packaged app therefore searched `/build/hmbrew/bin` and
`/build/loc/bin` instead of `/opt/homebrew/bin` and `/usr/local/bin` (so
`pi-acp`, `opencode`, `codex-acp` installed through Homebrew were invisible
under Finder's PATH; only `dsh` in `~/.local/bin`, found by a direct path, was
listed), and its macOS cache root was `~/Library/Cachxx`.

Evidence before (old `.dmg`, real HOME, minimal PATH, `/api/assistant/status`):
`[('dsh', True, '/Users/meomeo/.local/bin/dsh'), ('codex', False), ('opencode', False), ('pi', False), …]`;
`strings or_app_bridge` showed `/build/hmbrew/bin`, `/build/loc/bin` and
`Library/Cachxx` (0 occurrences of `/opt/homebrew/bin`, `Library/Caches`).

Fix: the sanitiser rewrites only the builder HOME (`/Users/<name>`,
`/home/<name>`) in Mach-O strings; load commands are still bounded by
`otool -L`/`-l` (no `/opt/homebrew`, `/usr/local`, `/Users/…`, `Library/Caches`).
The bundle verifier now asserts the three code constants survive in
`or_app_bridge`.

After (new `.dmg`, real HOME, minimal PATH): status reports
`dsh -> /Users/meomeo/.local/bin/dsh`, `opencode -> /opt/homebrew/bin/opencode`,
`pi -> /opt/homebrew/bin/pi-acp`.

## 3. Prompt could not be sent

The same sanitiser damage made the spawned harness PATH lack `/opt/homebrew/bin`
(`augmented_path()` = harness directories + PATH), so `pi-acp` (shebang
`#!/usr/bin/env node`) failed with `env: node: No such file or directory`:
`connect pi` answered a harness-side error and no prompt could be sent. With the
constant restored, `connect {"harness":"pi"}` returns `pi-acp 0.0.36` and
`POST /api/assistant/prompt {"text":"Say hello in one word."}` answered
`{"ok":true,"result":{"stopReason":"end_turn"}}` on both the `--headless-web`
surface and the Finder-launched desktop app (`127.0.0.1:8737`). `dsh` connects
and reaches its provider; its prompt returned the account's own provider error
(HTTP 405 "Your Organization is currently paused"), which is a provider
account state, not the app.

## Tests added / changed

- `crates/or_web/tests/assistant_acp_roundtrip.rs` (new):
  `a_fake_acp_harness_is_found_spawned_and_answers_a_prompt_under_finders_path`
  (fake `pi-acp` in `~/.local/bin`, PATH `/usr/bin:/bin:/usr/sbin:/sbin`,
  connect + prompt round trip), `a_harness_that_exits_at_start_reports_its_own_stderr_not_a_generic_failure`,
  `wildcard_binds_are_always_refused_and_the_auto_literal_means_unset`.
- `crates/or_os_adapter_mac_arm/src/probe.rs` test: `utun*`, link-local and LAN
  addresses are not selected; `tailscale*`/`tun*` remain.
- `scripts/test_sanitize_bundle_paths.py`: Mach-O string pass keeps
  `/opt/homebrew/bin`, `/usr/local/bin`, `Library/Caches` and strips only the
  builder home.
- `crates/or_web/src/server.rs`: wildcard always refused, `OR_WEB_BIND=auto`
  literal handled.

## Rebuild

`dist/Opencut-Reinforced-0.1.33-arm64.dmg` on `ssh mac`, rebuilt from commit
`b41c26d6`: 89,202,480 bytes, SHA-256
`ff261a12480701310f2d254eda2a2c327556ee3a92ed6ed66610a5de0e517b28` (the
pre-commit fix build was 88,564,274 B / `51444e36…`; UDZO is not byte-stable);
`codesign --verify --deep --strict` valid, `check_app_bundle.py --platform macos`
PASS, `otool` checks 22 Mach-O arm64 / minos <= 13.0 / no builder paths.
Linux gates: `check-repo.sh`, `cargo check --workspace --all-targets`,
`check-crate.sh` for `or_web`, `or_os_adapter_mac_arm`, `or_platform`, `or_ipc`,
`or_app_bridge --no-test`, `flutter analyze`, `flutter test settings_screen_test`.
