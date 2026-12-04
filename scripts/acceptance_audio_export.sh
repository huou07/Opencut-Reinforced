#!/usr/bin/env bash
# One layout of one project, moved out of the shared scratch directory before the
# next layout clears it.
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
project="$1"
work="$2"
profile="${OR_ACCEPTANCE_PROFILE:-mkv}"
library="${OR_FFMPEG_LIB_DIR:-$HOME/Library/Caches/OpencutReinforced/ffmpeg-8.1.3-macos-image-support/ffmpeg-install/lib}"

binary=""
for candidate in "$root"/target/release/deps/or_app_bridge-*; do
  case "$candidate" in
    *.d) continue ;;
  esac
  [ -f "$candidate" ] || continue
  if [ -z "$binary" ] || [ "$candidate" -nt "$binary" ]; then binary="$candidate"; fi
done
[ -n "$binary" ] || { echo "FAIL: build the benchmark binary first" >&2; exit 1; }

# A release binary OLDER than the newest source measures the tree as it was.
# `acceptance_adjustment.py` has this guard and this script did not, so the
# full-production run picked up a five-day-old binary that could not read a
# version 17 project and reported "project schema version 17 is not supported" —
# a real failure caused by the wrong binary rather than by the product.
newest=0
while IFS= read -r source; do
  stamp=$(stat -c %Y "$source" 2>/dev/null || stat -f %m "$source" 2>/dev/null || echo 0)
  [ "$stamp" -gt "$newest" ] && newest=$stamp
done < <(find "$root/crates" -name '*.rs' -type f \
  -not -path '*/tests/*' -not -path '*/benches/*' -not -path '*/examples/*')
# Stale means REBUILD, not fail: a person running an end-to-end builder wants the answer,
# and telling them to run cargo and come back turns one command into three. The rebuild is
# the only way to get a number that describes this tree.
if [ "$newest" -gt 0 ] && [ "$(stat -c %Y "$binary" 2>/dev/null || stat -f %m "$binary" 2>/dev/null || echo 0)" -lt "$newest" ]; then
  echo "-- the benchmark binary is older than the newest source; rebuilding it" >&2
  cargo test -p or_app_bridge --release --lib --no-run --locked --offline >/dev/null ||
    { echo "FAIL: the release or_app_bridge test binary could not be built" >&2; exit 1; }
  binary=""
  for candidate in "$root"/target/release/deps/or_app_bridge-*; do
    case "$candidate" in
      *.d) continue ;;
    esac
    [ -f "$candidate" ] || continue
    if [ -z "$binary" ] || [ "$candidate" -nt "$binary" ]; then binary="$candidate"; fi
  done
  [ -n "$binary" ] || { echo "FAIL: the rebuild produced no benchmark binary" >&2; exit 1; }
fi

# A SHARED fixed scratch path, cleaned at the START. `docs/reference/testing.md`
# names this exact shape: a remove before creating guards against a stale run and
# does nothing about the one this run leaves behind, and two runs at once write
# into one folder. Measured after a full-production pass: `/tmp/or-export-bench`
# still held a `project.mp4`. A unique folder with a trap removes it on every exit
# path, including a failed `grep` on the line below.
scratch="$(mktemp -d "${TMPDIR:-/tmp}/or-export-bench-XXXXXX")"
trap 'rm -rf -- "$scratch"' EXIT
# The benchmark binary must write where this script looks. The two halves used to agree by
# both spelling the literal path, which is not an agreement — it is a coincidence that a
# change on either side breaks silently. This variable is the agreement.
export OR_EXPORT_BENCH_DIR="$scratch"
DYLD_LIBRARY_PATH="$library" OR_PROJECT_BENCH="$project" OR_PROJECT_BENCH_PROFILE="$profile" \
  "$binary" export_project_benchmark --ignored --nocapture |
  grep '^OR_EXPORT_PROJECT' >/dev/null

extension=mkv; [ "$profile" = mp4 ] && extension=mp4
cp -- "$scratch/project.$extension" "$work/export-$profile.$extension"
