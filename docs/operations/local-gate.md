# Local Gate

Last reviewed: 2026-12-26

Purpose: which checks run where, and why CI is not the authority for local
product claims. Code: `scripts/local_gate.sh`, `scripts/acceptance.sh`.

## Split of authority

| Where | Runs | Authority |
|---|---|---|
| `debian` | `scripts/local_gate.sh debian`: hygiene, Rust workspace, clippy, fmt, Dart format/analyze, Flutter suite | The gate for this host |
| `ssh mac` | same script `macos`: native bundle, bridge smoke, `or_motion` | macOS gate |
| `ssh win11` | same script `win11` | Windows gate |
| GitHub Actions | `install-smoke.yml` (published `.deb`/`.flatpak`/Windows archive install+start), `repo-hygiene.yml`, `release-gate` | Mechanism check; no product compile/media download |

## Running

```bash
bash scripts/local_gate.sh debian
```

- Each host writes `docs/evidence/.local-gate/<label>.json` (git-ignored) with
  commit, branch, verdict, first failure, skipped lanes, duration; lane logs at
  `/tmp/or-local-gate-<label>-<lane>.log`.
- Flutter SDK chosen from `apps/or_app/.dart_tool/package_config.json`, not PATH
  (wrong SDK gives `Invalid SDK hash.` / exit 253).
- Flutter lanes require `apps/or_app/.dart_tool/package_config.json`, not merely
  `.dart_tool` (Windows staging creates that dir for FFmpeg).
- Host preconditions repaired before Flutter lanes: Windows stages
  `windows-ffmpeg-install` and sets `LIBCLANG_PATH`/PATH for bindgen; macOS links
  `macos-ffmpeg-install`; missing prefix names the staging script instead of
  downloading.
- Every lane bounded by `OR_GATE_LANE_TIMEOUT` (default 3600 s); timeout reports
  `TIMED OUT after Ns` and first failure `<lane> (timed out)`.
- Verdicts: `passed` (all lanes ran+passed), `partial` (some skipped, exits 0 but
  names `"skipped"`), `failed`.
- Capacity journey opt-in: `OR_LOCAL_GATE_JOURNEY=1` (downloads 22 MB clip,
  encodes 720 frames).
- Toolchain trap: macOS resolves `cargo`/`cargo-clippy` twice; gate resolves the
  `rust-toolchain.toml` pin by host triple and puts it first, requiring clippy
  beside cargo. Windows needs FFmpeg prefix on `LIB`, not just `PATH`.

### Browser lane

- `flutter-browser` runs `scripts/run_browser_lanes.sh`, collecting `@TestOn('browser')`
  tests per file with `OR_BROWSER_LANE_TIMEOUT` (default 300 s).
- Canary `apps/or_app/test/browser_canary_test.dart` runs first via `--canary`; a
  host that cannot load it sets `"skipped": ["flutter-browser"]` by measurement.
- `OR_BROWSER_LANES=0` skips the lane explicitly; an empty lane list (exit 1) is a
  real failure, not a skip.

### Secret scan

`acceptance.sh` reads the gitleaks version/SHA-256 from `repo-hygiene.yml`'s scan
step, caches at `$HOME/.cache/or-tools/gitleaks-<version>/` (`OR_TOOLS_CACHE`),
verifies digest, and answers UNVERIFIED if unavailable. Never use whichever
`gitleaks` is on PATH (Debian 8.16 ignores `[[allowlists]]`).

## CI jobs

| Job | Purpose |
|---|---|
| `install-smoke.yml` | published `.deb` via `test_linux_deb_install.sh` (GPLv3 notice+source offer), `.flatpak` install+headless start, Windows archive unzip+start, SHA256SUMS checked |
| `platform-verification.yml` | workspace/Flutter lanes on PR; native builds on `v*` tag or dispatch (`OR_VERIFY_DESKTOP_ON_PULL_REQUEST` opt-in) |
| `repo-hygiene.yml`, `release-gate` | source gate and aggregate merge gate |

Packaged journey supports `OR_PACKAGED_JOURNEY_LIGHT=1` (2 s 320×180 clip).
Speed claims live only in local `acceptance.sh` performance budget, not CI.

## Three hosts at one commit

```bash
git bundle create /tmp/or.bundle main
scp /tmp/or.bundle mac:~/or.bundle
ssh mac 'cd ~/Projects/or && git fetch ~/or.bundle main:refs/remotes/bundle/main && git reset --hard bundle/main'
# windows: same commands in a .bat, read log with `type`
rm /tmp/or.bundle
```

## Related

- [verification.md](verification.md)
- [local-macos.md](local-macos.md)
- [local-lab.md](local-lab.md)
- [reference/quality.md](../reference/quality.md)
