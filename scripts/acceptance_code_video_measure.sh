#!/usr/bin/env bash
# Exports the code-to-video project and checks what came back.
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
project="$1"
work="$2"

OR_ACCEPTANCE_PROFILE=mp4 bash "$root/scripts/acceptance_audio_export.sh" "$project" "$work" >/dev/null
python3 "$root/scripts/acceptance_code_video_check.py" "$work/export-mp4.mp4" "$project" "$work"
