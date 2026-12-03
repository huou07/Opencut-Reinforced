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

run_lane() {
  local name="$1"
  shift
  echo "== $name"
  if ! "$@" > "/tmp/or-local-gate-$label-$name.log" 2>&1; then
    status="failed"
    first_failure="${first_failure:-$name}"
    echo "   FAILED (log: /tmp/or-local-gate-$label-$name.log)"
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
  run_lane flutter-static bash -c "cd apps/or_app && dart format --output=none --set-exit-if-changed ."
  # `flutter analyze` and `flutter test` both run `pub get` first, which needs the network the
  # first time and whenever the lock file changes. A host without one -- the Mac in this lab
  # cannot resolve github.com -- then reports a pub failure, which is a fact about the host
  # and not about the product, so it is stated rather than counted as a lane failure.
  if [[ -d apps/or_app/.dart_tool ]]; then
    # `--no-pub` on both, and the reason is measured: with the packages already resolved
    # `flutter analyze --no-pub` answers in 3.6 s, while plain `flutter analyze` runs
    # `pub get` first and BLOCKS on the Flutter tool's startup lock when the machine has no
    # network -- "Waiting for another flutter command to release the startup lock" for
    # eleven minutes on the Mac. The lock file is real; what it was waiting for was a
    # `pub get` that could never finish.
    run_lane flutter-analyze bash -c "cd apps/or_app && flutter analyze --no-pub"
    # `--concurrency=8` because the default is one engine per core and twenty do not fit this
    # host: the tool sits in futex_do_wait while a flutter_tester never starts. Measured on
    # the same 1123 lanes: concurrency 1 = 152 s, 8 = 78 s, default = hangs.
    run_lane flutter-tests bash -c "cd apps/or_app && flutter test --concurrency=8 --no-pub"
  else
      {
      echo "== flutter analyze and test skipped: apps/or_app/.dart_tool is absent, and both"
      echo "   need a successful 'flutter pub get' first (network). Run it once, then re-run."
    } >&2
  fi
else
  echo "== flutter lanes skipped: flutter is not on PATH"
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

finished="$(date +%s)"
seconds=$((finished - started))
cat > "$report" <<JSON
{
  "label": "$label",
  "commit": "$commit",
  "branch": "$branch",
  "status": "$status",
  "first_failure": "${first_failure:-null}",
  "seconds": $seconds,
  "host": "$(uname -srm 2>/dev/null || echo unknown)",
  "finished": "$(date -u +%Y-%m-%dT%H:%M:%SZ)"
}
JSON
printf '%s\n' "{ \"label\": \"$label\", \"status\": \"$status\", \"commit\": \"${commit:0:8}\", \"seconds\": $seconds }"
[[ "$status" == "passed" ]]
