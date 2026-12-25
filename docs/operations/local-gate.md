# Local gate — the checks that run on the owner's machines

Last reviewed: 2026-12-13

Scope: which checks run where, and why CI is no longer the authority. This is
procedure; the gate's own code is [`scripts/local_gate.sh`](../../scripts/local_gate.sh)
and [`scripts/acceptance.sh`](../../scripts/acceptance.sh).

## Why the split exists

CI used to run everything: the whole Rust workspace, the whole Flutter suite, three
native builds, and a thirty-second 1080p export journey on each of them. That made a
two-core shared runner the authority on whether a 1080p VP9 export works, took twenty
minutes per push, and produced failures nobody could reproduce — a Media Foundation
encoder that opens and never emits a frame, an image that excludes `/usr/share/doc` from
its own installs.

The owner's three hosts are the real targets. They have the GPU, the codecs, the fonts
and the file systems the product ships to. So:

| Where | Runs | Authority |
|---|---|---|
| `debian` (this host) | `scripts/local_gate.sh debian` — hygiene, the whole Rust workspace, clippy, format, Dart format and analyse, the Flutter suite | **The gate.** Nothing is pushed until this passes |
| `ssh mac` | the same script with `macos` | The gate for what runs on macOS: the native bundle, the bridge smoke, `or_motion` |
| `ssh win11` | the same script with `win11` | The gate for what runs on Windows |
| GitHub Actions | `install-smoke.yml` — the published `.deb`, `.flatpak` and Windows archive installed on clean machines and started; `repo-hygiene.yml`; `release-gate` | **A mechanism check.** It compiles nothing and downloads no media, so it answers "does the artefact a person downloads install and start", not "is this fast enough" |

## Running it

```bash
bash scripts/local_gate.sh debian
```

Each host writes `docs/evidence/.local-gate/<label>.json` (git-ignored) with the commit,
branch, verdict, first failure, the lanes it could not run and the duration, so three hosts
at one commit can be compared without reading three logs. The per-lane logs are at
`/tmp/or-local-gate-<label>-<lane>.log`.

### The browser lane

`flutter-browser` runs `scripts/run_browser_lanes.sh`, which collects every test file
that declares `@TestOn('browser')` and runs each one with
`flutter test --platform chrome`. It is what proves the web platform *runs* rather
than merely compiles: the first time it ran (2026-12-09) three of five settings lanes
died with `Unsupported operation: _Namespace` because the store asked
`path_provider` for a directory a browser does not have.

Each file runs on its own under `OR_BROWSER_LANE_TIMEOUT` (default 300 s) so a host
that waits for a browser it cannot reach fails in minutes and names the file. A host
that cannot drive a browser at all sets `OR_BROWSER_LANES=0`; the lane is then listed
in `"skipped"` instead of reporting a pass it did not earn.

**The canary decides that, not a declaration.** `apps/or_app/test/browser_canary_test.dart`
asserts `1 == 1` and carries `@TestOn('browser')`; the gate runs it first through
`scripts/run_browser_lanes.sh --canary`, and a host where even that cannot load is recorded
as `"skipped": ["flutter-browser"]` by measurement rather than by a host-specific setting.
If the canary passes, every later browser failure is a real one. Any canary failure counts as a
host-level answer — including the timeout measured on the Windows host, which printed
`File modified during build. Build must be rerun.` and then hung until `timeout` killed it
(exit 124) — while exit status 1 from the lane script itself (an empty lane list) is a real
problem and fails the gate. Windows is in that state today: at `3463c075` and `cd9b9ca0` the
canary answered `File modified during build. Build must be rerun.` then
`Connection closed before test suite loaded.`, and at `445e787d` it hung to the 300 s bound, so
the lane is skipped there while Debian and macOS run it in full.

Two verdicts, not one. `passed` means every lane ran and passed; **`partial` means some
lanes did not run on this host at all** and the report names them in `"skipped"`. A host
without Flutter has not found a defect, so `partial` still exits 0 — but it cannot claim to
have run the whole gate, which is what the script said before this was split out (`flutter
is not on PATH` printed a line and the report still said `passed`).

The Flutter lanes pick their SDK from `apps/or_app/.dart_tool/package_config.json` rather
than from `PATH`, because this host has three and the wrong one fails only `flutter test`,
with `Can't load Kernel binary: Invalid SDK hash.` and exit 253. The gate prints which SDK
it chose; see [`local-lab.md`](local-lab.md#debian).

Every lane is bounded (`OR_GATE_LANE_TIMEOUT`, default 3600 s) and a lane killed that way
is reported as `TIMED OUT after Ns` with `"first_failure": "<lane> (timed out)"`. Before
this existed, a hung `dart format` on the Mac sat at 0.0 % CPU for half an hour and the
only honest description of the gate was "still running" — which is worse than a failure,
because nothing ever says so.

Before the Flutter lanes the gate also repairs host preconditions that a fresh
`git worktree` does not inherit and that fail in ways naming something else. On Windows it
stages `apps/or_app/.dart_tool/windows-ffmpeg-install` (`scripts/stage_windows_ffmpeg.ps1`)
when it is absent, and it exports `LIBCLANG_PATH` with `C:\msys64\clang64\bin` on `PATH`.
Without the first, `ffmpeg-sys-the-third` falls through to pkg-config, which is not
installed; without the second, bindgen cannot find `stddef.h`. On macOS it links
`apps/or_app/.dart_tool/macos-ffmpeg-install` at the LGPL prefix the crate expects, which is
exactly what [`local-macos.md`](local-macos.md) already tells a person to do by hand — it does
**not** run `scripts/stage_macos_ffmpeg.sh`, because downloading and compiling FFmpeg is not
something a verification lane may start doing on its own; if no prefix exists it says so and
names the script. All three surface the same way:
`Building native assets failed. See the logs for more details.`, with nothing in the log naming
the missing directory or the missing variable.

The Flutter lanes also ask whether the packages are RESOLVED, not whether `.dart_tool`
exists: the Windows staging step above creates that directory to hold an FFmpeg prefix, and
the guard used to accept it as proof. Measured on `win11` at `aea8766e`, a worktree whose
`.dart_tool/` held only `windows-ffmpeg-install` failed both lanes with
`37223 issues found` (every `expect`, `test` and `findsOneWidget` an undefined name) and
`cannot run without a dependency on either "package:flutter_test" or "package:test"` — two
messages that describe a broken project, for a worktree that had never run `flutter pub get`.
The guard now tests `apps/or_app/.dart_tool/package_config.json`, the file the tool reads.

Measured 2026-12-04 on the macOS host, which is why the third exists: at `3faf69f8` the gate in
`~/or-verify` (a fresh worktree) reported `{"status": "failed", "seconds": 103}` with only
`flutter-tests` red and no cause in its log, while the identical commit in `~/Projects/or`
passed in 140-226 s. The difference was one symlink.

The **capacity** journey is opt-in because it downloads a pinned 22 MB clip and encodes
720 frames:

```bash
OR_LOCAL_GATE_JOURNEY=1 bash scripts/local_gate.sh debian
```

CI no longer builds the product at all. Three jobs exist:

- `install-smoke.yml` downloads a **published** release and installs it on a clean machine:
  the `.deb` through the same `scripts/test_linux_deb_install.sh` the release uses (which
  also asserts the GPLv3 notice and the source offer), the `.flatpak` through
  `flatpak install --user` plus a headless start, and the Windows archive through unzip and
  a twenty-second start. Each checks the published `SHA256SUMS.txt` before trusting the file.
- `platform-verification.yml` keeps the whole-workspace and Flutter lanes, which are cheap,
  and the three native builds remain available for a release tag (`push: tags: v*`) and for
  `workflow_dispatch`. On a pull request they are skipped unless
  `OR_VERIFY_DESKTOP_ON_PULL_REQUEST` is set, which is now deliberately off.
- `repo-hygiene.yml` and the aggregate `release-gate`.

The packaged journey inside the matrix still exists and still supports
`OR_PACKAGED_JOURNEY_LIGHT=1` — a two-second 320×180 clip synthesised by the packaged helper
— so a tag build proves the mechanism in seconds rather than encoding 720 frames of 1080p on
a shared runner.

## The secret scan runs the pinned scanner

`scripts/acceptance.sh` used to run whatever `gitleaks` was on `PATH`. Debian ships
8.16.0, which reads the old `[allowlist]` table and silently ignores the
`[[allowlists]]` form `.gitleaks.toml` uses, so on 2026-12-13 it reported the two
recorded `design_authority_sha` false positives in a removed
`docs/execution/automation/V2_CONTRACT.json` as leaks — while the scanner CI pins
(8.30.1) read the same config and found none. A local lane that disagrees with CI in
the unsafe direction is worse than no lane: it teaches a reader to ignore the one scan
that looks for secrets.

The lane now reads the version and SHA-256 out of `repo-hygiene.yml`'s own scan step,
caches the binary under `$HOME/.cache/or-tools/gitleaks-<version>/` (override with
`OR_TOOLS_CACHE`), verifies the digest before running it, and answers UNVERIFIED with
a sentence if the binary is neither cached nor fetchable. One pin, one scanner, on
both sides.

## What CI still has to do

The light journey proves the mechanism and nothing about speed. Everything about speed
lives in `scripts/acceptance.sh` and its performance budget, which runs here: a shared
runner's timing is a fact about the runner.

## The three hosts at one commit

A local gate on one machine is a statement about one machine. Transport is a bundle, so
nothing needs a network account:

```bash
git bundle create /tmp/or.bundle main
scp /tmp/or.bundle mac:~/or.bundle
ssh mac 'cd ~/Projects/or && git fetch ~/or.bundle main:refs/remotes/bundle/main && git reset --hard bundle/main'
# windows: write a .bat that runs the same two commands and read its log with `type`
rm /tmp/or.bundle
```

Three traps, all found by failing: **macOS resolves `cargo` twice**, so `~/.cargo/bin` must
come first or `cargo test` fails `could not execute process 'rustc -vV' (never executed)`;
**macOS also resolves `cargo-clippy` twice**, and the first run on that host did exactly
that — `cargo test` on this host carried the tree through, then `cargo clippy` found
`/opt/homebrew/bin/cargo-clippy` and stopped with `error[E0514]: found crate 'url' compiled
by an incompatible version of rustc ... (rustc 1.98.0 (Homebrew))`, a message that names a
mismatch between two compilers reporting the same version. The gate now resolves the
toolchain `rust-toolchain.toml` pins (`1.98.0`) by host triple and puts it first, on the same
rule the Flutter lanes already used, and it requires `cargo-clippy` beside `cargo` because a
toolchain with one and not the other is precisely what mixed them;
**Windows needs the FFmpeg prefix on `LIB`**, not only `PATH`, or the linker answers
`LNK1181: cannot open input file 'avutil.lib'`.
