#!/usr/bin/env bash
# Exports an audio project and measures the music and the cues in the delivered
# file. Split from the builder so the builder states the timeline and this states
# the result, and so the measurement can be re-run on an existing project.
#
# Usage: bash scripts/acceptance_audio_measure.sh PROJECT WORKDIR
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
project="$1"
work="$2"

profiles=(mp4 mkv)
exported=()
for profile in "${profiles[@]}"; do
  OR_ACCEPTANCE_PROFILE="$profile" bash "$root/scripts/acceptance_audio_export.sh" \
    "$project" "$work" >/dev/null
  extension=mkv
  [ "$profile" = mp4 ] && extension=mp4
  exported+=("$work/export-$profile.$extension")
done

python3 "$root/scripts/acceptance_audio_check.py" "${exported[@]}"
