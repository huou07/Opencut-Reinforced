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

scratch="${TMPDIR:-/tmp}/or-export-bench"
rm -f -- "$scratch"/project.* 2>/dev/null || true
DYLD_LIBRARY_PATH="$library" OR_PROJECT_BENCH="$project" OR_PROJECT_BENCH_PROFILE="$profile" \
  "$binary" export_project_benchmark --ignored --nocapture |
  grep '^OR_EXPORT_PROJECT' >/dev/null

extension=mkv; [ "$profile" = mp4 ] && extension=mp4
cp -- "$scratch/project.$extension" "$work/export-$profile.$extension"
