#!/usr/bin/env bash
# Targeted Rust gate for one crate: format, check, then tests.
# Usage: scripts/check-crate.sh <package> [--filter <substring>] [--test <target>] [--no-test]
# Prints one line per stage; on failure prints the captured log tail and exits non-zero.
set -euo pipefail

root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"

if ! command -v cargo >/dev/null 2>&1 && [[ -x "${CARGO_HOME:-$HOME/.cargo}/bin/cargo" ]]; then
  PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH"
fi
if ! command -v cargo >/dev/null 2>&1; then
  printf 'FAIL: cargo is not on PATH (export PATH="$HOME/.cargo/bin:$PATH")\n' >&2
  exit 2
fi

# Test binaries link the FFmpeg prefix dynamically; cargo's rpath only covers
# the bundle layout ($ORIGIN), so a dev test run needs the prefix lib on the
# loader search path. Read FFMPEG_DIR from the environment or the user cargo config.
ffmpeg_prefix="${FFMPEG_DIR:-}"
if [[ -z "$ffmpeg_prefix" ]]; then
  cargo_config="${CARGO_HOME:-$HOME/.cargo}/config.toml"
  if [[ -f "$cargo_config" ]]; then
    ffmpeg_prefix="$(sed -n 's/.*FFMPEG_DIR *= *{ *value *= *"\([^"]*\)".*/\1/p' "$cargo_config" | head -n 1)"
  fi
fi
if [[ -n "$ffmpeg_prefix" && -d "$ffmpeg_prefix/lib" ]]; then
  case "$(uname -s)" in
    Darwin) export DYLD_FALLBACK_LIBRARY_PATH="$ffmpeg_prefix/lib${DYLD_FALLBACK_LIBRARY_PATH:+:$DYLD_FALLBACK_LIBRARY_PATH}" ;;
    *) export LD_LIBRARY_PATH="$ffmpeg_prefix/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}" ;;
  esac
fi

package="${1:-}"
if [[ -z "$package" || "$package" == --* ]]; then
  sed -n '2,4p' "$0" >&2
  exit 2
fi
shift
filter=""
test_target=""
run_tests=1
while [[ $# -gt 0 ]]; do
  case "$1" in
    --filter) [[ $# -ge 2 ]] || { echo "FAIL: --filter needs a value" >&2; exit 2; }; filter="$2"; shift 2 ;;
    --test) [[ $# -ge 2 ]] || { echo "FAIL: --test needs a target" >&2; exit 2; }; test_target="$2"; shift 2 ;;
    --no-test) run_tests=0; shift ;;
    *) echo "FAIL: unknown option $1" >&2; exit 2 ;;
  esac
done

log="$(mktemp)"
trap 'rm -f "$log"' EXIT

run_stage() {
  local label="$1"; shift
  local started=$SECONDS
  if "$@" >"$log" 2>&1; then
    printf '%s: PASS (%ss)\n' "$label" "$((SECONDS - started))"
    return 0
  fi
  printf '%s: FAIL (%ss)\n' "$label" "$((SECONDS - started))" >&2
  tail -n 60 "$log" >&2
  exit 1
}

run_stage "fmt $package" cargo fmt --check -p "$package"
run_stage "check $package" cargo check -p "$package" --all-targets

if (( run_tests )); then
  args=(cargo test -p "$package")
  [[ -n "$test_target" ]] && args+=(--test "$test_target")
  args+=(--)
  [[ "$package" == "or_app_bridge" ]] && args+=(--test-threads=1)
  [[ -n "$filter" ]] && args+=("$filter")
  run_stage "test $package" "${args[@]}"
fi
