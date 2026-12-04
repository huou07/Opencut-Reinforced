#!/usr/bin/env bash
# Exports a cinematic project through both layouts and measures the claims a cut
# has to keep. Split from the builder for the same reason as the compositing pair:
# the builder states the timeline, this states the result.
#
# Usage: bash scripts/acceptance_cinematic_measure.sh PROJECT WORKDIR
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
project="$1"
work="$2"

for profile in mp4 mkv; do
  OR_ACCEPTANCE_PROFILE="$profile" bash "$root/scripts/acceptance_audio_export.sh" \
    "$project" "$work" >/dev/null
done
python3 "$root/scripts/acceptance_cinematic_check.py" \
  "$work/export-mp4.mp4" "$work/export-mkv.mkv" "$project"
