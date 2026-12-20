#!/usr/bin/env bash
# The gate that runs on the owner's three machines, and the one CI no longer replaces.
#
# Why this exists: CI used to be the place the whole product was exercised. That made every
# push a twenty-minute round trip over hardware nobody chose, and it made a two-core shared
# runner the authority on whether a 1080p export works. The owner's three hosts are the real
# targets -- they have the GPU, the codecs, the fonts and the file systems the product ships
# to -- so they run the full lane and CI runs a mechanism check.
#
# Usage, on each host:
#   bash scripts/local_gate.sh <label>
#
# It writes one JSON line to docs/evidence/.local-gate/<label>.json so the three results can
# be compared, and exits non-zero on the first lane that fails.
set -euo pipefail

label="${1:?usage: local_gate.sh <label> (for example debian, macos, win11)}"
repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$repo_root"

evidence="docs/evidence/.local-gate"
mkdir -p "$evidence"
report="$evidence/$label.json"
started="$(date +%s)"
commit="$(git rev-parse HEAD)"
branch="$(git rev-parse --abbrev-ref HEAD)"
status="passed"
first_failure=""
# Lanes this host could not run at all. Kept separate from `status` because a host that
# cannot run Flutter is a fact about the HOST, while `status: passed` would be a claim
# about the PRODUCT -- and the report used to make that claim for three lanes it had
# just skipped (the `flutter is not on PATH` branch below printed a line and still
# wrote `"status": "passed"`, so a gate run with a broken PATH looked like a full pass).
skipped=()

# The FFmpeg the repository builds is not on the loader path, so every binary that links it
# needs this. It is set here rather than in each step because forgetting it once produced
# `libavutil.so.60: cannot open shared object file` and an exit 127 that looked like a crash.
#
# Windows is listed separately because its prefix lives elsewhere and its linkage is
# different: MSVC needs the .lib directory on `LIB`, and without it the link fails with
# `LNK1181: cannot open input file 'avutil.lib'` -- a message about a file that IS there.
case "$(uname -s)" in
  MINGW*|MSYS*|CYGWIN*)
    ffmpeg_prefix="${OR_FFMPEG_PREFIX:-/c/orb/tmp/ffmpeg-8.1.3-install}"
    if [[ -d "$ffmpeg_prefix/lib" ]]; then
      # NO `cygpath`: that is a Cygwin tool and Git for Windows does not ship it, so the
      # first version produced an EMPTY FFMPEG_DIR and `ffmpeg-sys-the-third` fell through to
      # pkg-config with the message "The file libavutil.pc needs to be installed". A missing
      # tool became a missing library.
      #
      # rustc and the MSVC linker both want a Windows path, and the mapping from `/c/...` is
      # mechanical. `sed` is on PATH in Git's bash; `${x//pattern/replacement}` is not enough
      # here because the drive letter is a character, not a field.
      win_prefix="$(printf '%s' "$ffmpeg_prefix" | sed -E 's#^/([a-zA-Z])/#\1:/#')"
      # A path that did NOT convert is caught rather than trusted: an empty FFMPEG_DIR is
      # exactly what made the crate fall through to pkg-config in the first place.
      case "$win_prefix" in
        [A-Za-z]:/*) ;;
        *) echo "cannot convert $ffmpeg_prefix to a Windows path" >&2; exit 2 ;;
      esac
      export PATH="$ffmpeg_prefix/bin:$PATH"
      export LIB="$win_prefix/lib;${LIB:-}"
      export PKG_CONFIG_PATH="$win_prefix/lib/pkgconfig;${PKG_CONFIG_PATH:-}"
      # FFMPEG_DIR is what the crate reads FIRST, before pkg-config, so this is the one that
      # has to be right.
      export FFMPEG_DIR="$win_prefix"
    fi
    # bindgen opens libclang from `LIBCLANG_PATH`, and clang then loads its own sibling DLLs
    # from that directory -- so the directory has to be on PATH as well as named. Without it
    # every Rust build that runs bindgen dies with, in order,
    #   C:\...\windows-ffmpeg-install\include\libavutil/adler32.h:30:10:
    #     fatal error: 'stddef.h' file not found
    #   Unable to generate bindings: ClangDiagnostic("... 'stddef.h' file not found\n")
    #   error: failed to run custom build command for `ffmpeg-sys-the-third`
    # and only the LAST line reaches the gate's tail, where it reads as a product failure.
    # `docs/reference/testing.md` lists this as a prerequisite of the manual run; a gate that
    # can state it itself should, because a fresh worktree on this host does not have it.
    if [[ -z "${LIBCLANG_PATH:-}" && -f /c/msys64/clang64/bin/libclang.dll ]]; then
      export LIBCLANG_PATH='C:\msys64\clang64\bin\libclang.dll'
      export PATH="/c/msys64/clang64/bin:$PATH"
    fi
    # The documented Windows toolchain order: CPython and the MSVC tools before msys64, or a
    # lane picks the msys python that cannot open a `C:\...` script path.
    if [[ -d /c/orb/flutter/bin ]]; then
      export PATH="/c/orb/flutter/bin:$PATH"
    fi
    ;;
  *)
    ffmpeg_prefix="${OR_FFMPEG_PREFIX:-$HOME/or-build/ffmpeg-8.1.3-install}"
    if [[ -d "$ffmpeg_prefix/lib" ]]; then
      export LD_LIBRARY_PATH="$ffmpeg_prefix/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
      export DYLD_LIBRARY_PATH="$ffmpeg_prefix/lib${DYLD_LIBRARY_PATH:+:$DYLD_LIBRARY_PATH}"
      export PKG_CONFIG_PATH="$ffmpeg_prefix/lib/pkgconfig${PKG_CONFIG_PATH:+:$PKG_CONFIG_PATH}"
      export FFMPEG_DIR="$ffmpeg_prefix"
    fi
    ;;
esac

# WHICH Rust, for the same reason as WHICH Flutter below, and found the same way: by a lane
# that failed on macOS. Homebrew's `rust` formula ships its own `cargo`, `rustc`,
# `cargo-clippy` and `clippy-driver` as symlinks into its Cellar, and they shadow the rustup
# shims on PATH while reporting the SAME version as the pinned toolchain. `cargo test` then
# runs one rustc and `cargo clippy` finds the other, and the build stops with
#   error[E0514]: found crate `serde` compiled by an incompatible version of rustc
#   ... please recompile that crate using this compiler (rustc 1.98.0 ... (Homebrew))
# which names a mismatch between two compilers that both print 1.98.0. The other half of the
# same trap: `~/.rustup/toolchains/stable-<host>/bin` here carries `cargo` and NO
# `cargo-clippy`, while `~/.rustup/toolchains/1.98.0-<host>/bin` carries both -- so a
# resolution that looks for `cargo` alone quietly hands the clippy lane to Homebrew.
#
# The rule is therefore about the pair, not about `cargo` in isolation: find the pinned
# toolchain, require `cargo-clippy` beside `cargo`, and put that one directory first.
rust_bin=""
cargo_home="${CARGO_HOME:-$HOME/.cargo}"
if [[ "$(cd -- "$(dirname -- "$(command -v cargo)")" && pwd -P)" == "$(cd -- "$cargo_home/bin" 2>/dev/null && pwd -P)" ]]; then
  # A `cargo` in CARGO_HOME/bin IS the rustup shim, which already resolves the pinned
  # toolchain per directory -- and `cargo-clippy` from the same directory is the same shim,
  # so there is nothing to fix and nothing to say.
  :
else
  if command -v rustup >/dev/null 2>&1; then
    rust_bin="$(dirname -- "$(rustup which cargo 2>/dev/null)")" || rust_bin=""
  fi
  if [[ ! -x "$rust_bin/cargo-clippy" && ! -x "$rust_bin/cargo-clippy.exe" ]]; then
    pinned="$(sed -n 's/^channel[[:space:]]*=[[:space:]]*"\(.*\)"/\1/p' rust-toolchain.toml)"
    # `|| true`: on a host with no rustc at all the substitution fails, and `set -e` would end
    # the gate with no lane run and no report written.
    host_triple="$(rustc -vV 2>/dev/null | sed -n 's/^host: //p')" || true
    rust_bin=""
    if [[ -n "$pinned" && -n "$host_triple" ]]; then
      for candidate in "$HOME/.rustup/toolchains/$pinned-$host_triple" \
                       "$HOME/.rustup/toolchains/stable-$host_triple"; do
        if [[ -x "$candidate/bin/cargo" && ( -x "$candidate/bin/cargo-clippy" || -x "$candidate/bin/cargo-clippy.exe" ) ]]; then
          rust_bin="$candidate/bin"
          break
        fi
      done
    fi
  fi
  if [[ -n "$rust_bin" && -d "$rust_bin" ]]; then
    resolved_rust="$(cd -- "$rust_bin" && pwd -P)"
    cargo_bin="$(cd -- "$(dirname -- "$(command -v cargo)")" && pwd -P)"
    echo "== using the Rust toolchain rust-toolchain.toml pins: $resolved_rust"
    echo "   (cargo on PATH is $cargo_bin; mixing two rustc builds fails as E0514)"
    export PATH="$resolved_rust:$PATH"
  else
    echo "WARN: could not resolve the pinned Rust toolchain; the clippy lane may mix two rustc builds"
  fi
fi

# Every lane is bounded. A lane without a bound does not fail, it WAITS -- and a gate that
# waits is indistinguishable from a gate that is working, which is how the first macOS run
# of this script sat in `dart format` for half an hour at 0 % CPU and would have sat there
# for the rest of the day. The cause that day was a quarantined Dart binary (Gatekeeper
# assessment never returned); the cause does not matter, because the report has to say
# something either way. `OR_GATE_LANE_TIMEOUT` raises or lowers it for one run.
lane_timeout="${OR_GATE_LANE_TIMEOUT:-3600}"
if ! command -v timeout >/dev/null 2>&1; then
  # Said once, loudly, rather than per lane: a host without `timeout` gets the old
  # unbounded behaviour and a person reading the report should know why.
  echo "WARN: no timeout(1) on this host; lanes are unbounded and a hung tool will hang the gate"
  lane_timeout=0
fi

run_lane() {
  local name="$1"
  shift
  echo "== $name"
  local -a bounded=("$@")
  if (( lane_timeout > 0 )); then
    bounded=(timeout "$lane_timeout" "$@")
  fi
  # `code=$?` as its own statement: inside `if ! cmd; then` the status is the negated one,
  # so the first version of this reported every failure as exit 0 and could never tell a
  # timeout from a red lane.
  local code=0
  "${bounded[@]}" > "/tmp/or-local-gate-$label-$name.log" 2>&1 || code=$?
  if (( code != 0 )); then
    status="failed"
    # 124 and 137 are `timeout`'s own codes (SIGTERM and SIGKILL), so a lane that sat still
    # long enough to be killed is reported as such instead of as a mysterious failure. The
    # `first_failure` is recorded INSIDE each branch: recording it before them tagged a
    # timeout as a plain failure, which is the one word the report exists to get right.
    if (( code == 124 || code == 137 )) && (( lane_timeout > 0 )); then
      echo "   TIMED OUT after ${lane_timeout}s (log: /tmp/or-local-gate-$label-$name.log)"
      first_failure="${first_failure:-$name (timed out)}"
    else
      echo "   FAILED (log: /tmp/or-local-gate-$label-$name.log)"
      first_failure="${first_failure:-$name}"
    fi
    tail -20 "/tmp/or-local-gate-$label-$name.log" | sed 's/^/   /'
  else
    echo "   ok"
  fi
}

# One lane per question. The order is by failure cost: a repository that cannot pass its own
# hygiene checks should not spend twelve minutes building.
run_lane hygiene bash scripts/check-repo.sh
run_lane rust cargo test --workspace --offline
run_lane clippy cargo clippy --workspace --all-targets --locked --offline -- -D warnings
run_lane format cargo fmt --all -- --check

if command -v flutter >/dev/null 2>&1; then
  # WHICH Flutter, not merely whether there is one. `apps/or_app/.dart_tool` records the SDK
  # it was resolved against, and a different SDK on PATH compiles the native-assets hook
  # against a kernel it cannot read: the lanes do not fail loudly, they fail with
  #   Can't load Kernel binary: Invalid SDK hash.
  #   Building native assets failed. ... Hook exited with a reserved exit code: 253.
  # which reads like a broken project rather than a broken PATH. This host has three
  # SDKs (~/.local/share/flutter 3.47.7, ~/.local/share/flutter-3.47.5, ~/or-build/flutter
  # 3.47.5) and docs/operations/local-lab.md names the third, so the mismatch is the
  # DOCUMENTED setup, not an accident. The resolved SDK wins: it is the one the tree was
  # actually built against, and switching it needs `flutter pub get`, not a PATH edit.
  resolved_sdk="$(python3 - <<'RESOLVED'
import json, re, sys
try:
    data = json.load(open('apps/or_app/.dart_tool/package_config.json'))
except Exception:
    sys.exit(0)
for package in data.get('packages', []):
    root = package.get('rootUri', '')
    match = re.match(r'^file://(.*?)/packages/flutter$', root)
    if match:
        print(match.group(1))
        break
RESOLVED
)"
  if [[ -n "$resolved_sdk" && -x "$resolved_sdk/bin/flutter" ]]; then
    on_path="$(cd -- "$(dirname -- "$(command -v flutter)")/.." && pwd -P)"
    if [[ "$(cd -- "$resolved_sdk" && pwd -P)" != "$on_path" ]]; then
      echo "== using the Flutter the tree was resolved against: $resolved_sdk"
      echo "   (the one on PATH is $on_path, and a different SDK makes the native-assets hook fail)"
      export PATH="$resolved_sdk/bin:$PATH"
    fi
  fi
  run_lane flutter-static bash -c "cd apps/or_app && dart format --output=none --set-exit-if-changed ."
  # The WINDOWS hook needs a staged FFmpeg prefix, and a host that has not staged one fails
  # `flutter test` with `failed to run custom build command for ffmpeg-sys-the-third` followed
  # by `The pkg-config command could not be found` -- neither of which names the missing
  # directory or the script that stages it. Measured on the Windows host 2026-12-04: the whole
  # gate went green on six lanes and stopped there, so the report read "one lane failed" for a
  # host that had simply never run `scripts/stage_windows_ffmpeg.ps1` in this worktree.
  #
  # The MACOS hook has the same precondition and had no equivalent, so a fresh worktree failed
  # `flutter-tests` with `Building native assets failed` and nothing in the log naming the link
  # it wanted. Measured 2026-12-04 on the macOS host: `~/or-verify/apps/or_app/.dart_tool/` held
  # no `macos-ffmpeg-install`, while `~/Projects/or` had one pointing at the LGPL prefix, and the
  # same commit passed in the directory that had it. `docs/operations/local-macos.md:96-100`
  # documents the symlink, so this only automates what the page already tells a person to do --
  # it does not build a prefix: `scripts/stage_macos_ffmpeg.sh` downloads and compiles FFmpeg,
  # which is not something a verification lane may start doing behind the operator's back.
  case "$(uname -s)" in
    MINGW*|MSYS*|CYGWIN*)
      if [[ ! -d apps/or_app/.dart_tool/windows-ffmpeg-install/lib ]]; then
        echo "== staging the Windows FFmpeg prefix the bridge hook looks for"
        powershell -NoProfile -ExecutionPolicy Bypass \
          -File scripts/stage_windows_ffmpeg.ps1 || \
          echo "WARN: staging failed; the flutter-tests lane will fail on ffmpeg-sys-the-third"
      fi
      ;;
    Darwin)
      macos_prefix="$HOME/Library/Caches/OpencutReinforced/ffmpeg-8.1.3-macos-image-support/ffmpeg-install"
      if [[ ! -d apps/or_app/.dart_tool/macos-ffmpeg-install/lib ]]; then
        if [[ -d "$macos_prefix/lib" ]]; then
          echo "== linking the macOS FFmpeg prefix the bridge hook looks for"
          mkdir -p apps/or_app/.dart_tool
          ln -sfn "$macos_prefix" apps/or_app/.dart_tool/macos-ffmpeg-install || \
            echo "WARN: linking failed; the flutter-tests lane will fail on the FFmpeg prefix"
        else
          echo "== WARN: no macOS FFmpeg prefix at $macos_prefix"
          echo "   run scripts/stage_macos_ffmpeg.sh, or the flutter-tests lane will fail here"
        fi
      fi
      ;;
  esac
  # `flutter analyze` and `flutter test` both run `pub get` first, which needs the network the
  # first time and whenever the lock file changes. A host without one -- the Mac in this lab
  # cannot resolve github.com -- then reports a pub failure, which is a fact about the host
  # and not about the product, so it is stated rather than counted as a lane failure.
  # The question is whether the packages are RESOLVED, and `.dart_tool` being a directory
  # does not answer it. Measured on the Windows host 2026-12-04 at `aea8766e`: the staging
  # step above CREATED `apps/or_app/.dart_tool` to hold `windows-ffmpeg-install`, so this
  # test passed on a worktree with no `package_config.json`, and both lanes ran against an
  # unresolved tree. `flutter analyze --no-pub` answered `37223 issues found` (every
  # `expect`, `test` and `findsOneWidget` an undefined name) and `flutter test --no-pub`
  # answered `cannot run without a dependency on either "package:flutter_test" or
  # "package:test"`, and the report read "two lanes failed" for a worktree that had simply
  # never run `flutter pub get`. Checking the file the tool actually reads is the only
  # check that cannot be fooled by a directory somebody made for another reason.
  if [[ -f apps/or_app/.dart_tool/package_config.json ]]; then
    # `--no-pub` on both, and the reason is measured: with the packages already resolved
    # `flutter analyze --no-pub` answers in 3.6 s, while plain `flutter analyze` runs
    # `pub get` first and BLOCKS on the Flutter tool's startup lock when the machine has no
    # network -- "Waiting for another flutter command to release the startup lock" for
    # eleven minutes on the Mac. The lock file is real; what it was waiting for was a
    # `pub get` that could never finish.
    run_lane flutter-analyze bash -c "cd apps/or_app && flutter analyze --no-pub"
    # The browser target, compiled. `flutter analyze` reads Dart; the web compiler reads
    # Dart AND the interop it produces, and they disagree: on 2026-12-09
    # `controller.onCancel = source.close;` passed analyze and failed here with
    # "Tear-offs of external extension type interop member 'close' are disallowed". The
    # browser lanes below are what caught it, after the gate had already gone red on two
    # hosts. 18 s on Debian 13, and it is the only lane that compiles the target the
    # product now ships.
    run_lane flutter-web-build bash -c "cd apps/or_app && flutter build web --no-pub --no-tree-shake-icons --no-wasm-dry-run --no-web-resources-cdn"
    # Booting that build in a browser: the compile lane cannot see a page that mounts
    # and then throws. It could not on 2026-12-09 — `stderr.writeln` inside a `catch` in
    # main() threw `Unsupported operation: StdIOUtils._getStdioOutputStream`, which
    # nothing but a real boot reported. Runs after the build lane because it reads
    # build/web.
    run_lane flutter-browser-boot bash scripts/run_browser_boot.sh
    # `--concurrency=8` because the default is one engine per core and twenty do not fit this
    # host: the tool sits in futex_do_wait while a flutter_tester never starts. Measured on
    # the same 1123 lanes: concurrency 1 = 152 s, 8 = 78 s, default = hangs.
    run_lane flutter-tests bash -c "cd apps/or_app && flutter test --concurrency=8 --no-pub"
    # The browser lanes: `flutter test --platform chrome` on the files that declare
    # @TestOn('browser'). Without this the web platform compiles and nothing proves it
    # runs — the first browser run of the settings lanes failed three of five with
    # "Unsupported operation: _Namespace".
    #
    # `OR_BROWSER_LANES=0` turns the lane off on a host where a browser cannot be
    # driven yet, and the result then SAYS SO in `skipped` rather than reporting a
    # pass it did not earn. Windows is in that state on 2026-12-09: the browser is
    # launched and the connection to the tool is closed before the suite loads
    # ("Connection closed before test suite loaded"), after the native-assets cold
    # build was fixed. See docs/evidence/2026-12-09/the-ui-compiles-for-the-browser.md.
    if [[ "${OR_BROWSER_LANES:-1}" == "0" ]]; then
      echo "== flutter-browser skipped: OR_BROWSER_LANES=0 on this host"
      skipped+=(flutter-browser)
    else
      # The canary decides whether this host can load a browser suite at all. It is one
      # lane that asserts `1 == 1`; when even that cannot load, the reason is the host and
      # the lane is recorded as skipped with the reason, which turns the report `partial`
      # rather than claiming a pass or reporting a product failure that does not exist.
      # Measured 2026-12-09 on the Windows host, at two revisions: `File modified during
      # build. Build must be rerun.` and then `Connection closed before test suite
      # loaded.` — see `apps/or_app/test/browser_canary_test.dart`.
      canary_status=0
      bash scripts/run_browser_lanes.sh --canary || canary_status=$?
      if [[ "$canary_status" == "78" ]]; then
        echo "== flutter-browser skipped: this host cannot load a browser suite at all"
        skipped+=(flutter-browser)
      elif [[ "$canary_status" != "0" ]]; then
        # Anything but a successful canary is a host-level answer, so it cannot be a
        # product failure; a script-level problem (the lane list came back empty) is 1 and
        # is reported as one.
        if [[ "$canary_status" == "1" ]]; then
          echo "== flutter-browser could not be listed on this host (status 1)" >&2
          status="failed"
          first_failure="${first_failure:-flutter-browser-canary}"
        else
          echo "== flutter-browser skipped: the canary answered $canary_status, not 0"
          skipped+=(flutter-browser)
        fi
      else
        run_lane flutter-browser bash scripts/run_browser_lanes.sh
      fi
    fi
  else
      {
      echo "== flutter analyze and test skipped: apps/or_app/.dart_tool/package_config.json is"
      echo "   absent, and both need a successful 'flutter pub get' first (network). Run it once,"
      echo "   then re-run. A directory at .dart_tool is not enough: this script creates one to"
      echo "   stage an FFmpeg prefix, and an unresolved tree fails the two lanes with 37 000"
      echo "   undefined names rather than with the fact that it was never resolved."
    } >&2
    skipped+=(flutter-analyze flutter-web-build flutter-browser-boot flutter-tests flutter-browser)
  fi
else
  echo "== flutter lanes skipped: flutter is not on PATH"
  skipped+=(flutter-static flutter-analyze flutter-web-build flutter-browser-boot flutter-tests flutter-browser)
fi

if [[ "${OR_LOCAL_GATE_LIGHT:-0}" != "1" ]]; then
  # The capacity run: this is the one CI no longer does, and the reason the light journey
  # exists. It downloads a pinned 22 MB 1080p clip and encodes 720 frames, so it is opt-in
  # per host through the environment rather than imposed by this script.
  if [[ "${OR_LOCAL_GATE_JOURNEY:-0}" == "1" ]]; then
    run_lane packaged-journey python3 scripts/run_packaged_desktop_journey.py
  else
    echo "== packaged journey skipped (set OR_LOCAL_GATE_JOURNEY=1 to run the 30-second capacity journey)"
  fi
fi

if [[ ${#skipped[@]} -gt 0 && "$status" == "passed" ]]; then
  status="partial"
fi

finished="$(date +%s)"
seconds=$((finished - started))
# The skipped list is a JSON array, built here rather than inline so an empty list is
# still an array and a reader never has to tell "no lanes skipped" from "unknown".
skipped_json=""
# An index loop, not `for name in ${skipped[*]+...}`: that spelling is SC2048 and this
# file is linted on the hosts that have shellcheck, so the one host without it (Debian
# here) would have been the only place a shell defect could hide.
for ((index = 0; index < ${#skipped[@]}; index++)); do
  skipped_json="${skipped_json:+$skipped_json, }\"${skipped[index]}\""
done
cat > "$report" <<JSON
{
  "label": "$label",
  "commit": "$commit",
  "branch": "$branch",
  "status": "$status",
  "skipped": [$skipped_json],
  "first_failure": "${first_failure:-null}",
  "seconds": $seconds,
  "host": "$(uname -srm 2>/dev/null || echo unknown)",
  "finished": "$(date -u +%Y-%m-%dT%H:%M:%SZ)"
}
JSON
if [[ ${#skipped[@]} -gt 0 ]]; then
  printf '%s\n' "== ${#skipped[@]} lane(s) did not run on this host: ${skipped[*]}"
fi
printf '%s\n' "{ \"label\": \"$label\", \"status\": \"$status\", \"commit\": \"${commit:0:8}\", \"seconds\": $seconds, \"skipped\": [$skipped_json] }"
# `partial` exits 0 on purpose: a host without Flutter has not found a defect in the
# product. It just must not be able to say it ran the whole gate.
[[ "$status" != "failed" ]]
