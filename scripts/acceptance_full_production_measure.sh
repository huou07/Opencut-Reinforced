#!/usr/bin/env bash
# Reopens the full production, edits one thing, saves, exports, and measures.
#
# The reopen step is the point: a project that exports correctly but loses a field
# on save is not a finished project. So this saves through the ordinary path, reads
# the document back, changes one caption and one clip, and exports — which is what
# "edit one sentence and re-export" means in the mission's success sentence.
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
project="$1"
work="$2"
or="$root/target/debug/or"

OR_ACCEPTANCE_PROFILE=mp4 bash "$root/scripts/acceptance_audio_export.sh" "$project" "$work" >/dev/null
cp -- "$work/export-mp4.mp4" "$work/before-edit.mp4"

# Reopen through a session, the way the app does, and change one caption.
descriptor="$work/reopen.descriptor.json"
rm -f -- "$descriptor"
"$or" session serve --file "$project" --descriptor "$descriptor" --json >/dev/null 2>&1 &
server=$!
for _ in $(seq 1 80); do
  [ -s "$descriptor" ] && break
  sleep 0.1
done
python3 "$root/scripts/acceptance_full_production_edit.py" "$or" "$descriptor" "$work"
"$or" project save --attach "$descriptor" --json >/dev/null
kill "$server" 2>/dev/null || true
wait "$server" 2>/dev/null || true

# Export again: only the changed dependency should differ, and everything else has
# to be identical to the first export.
OR_ACCEPTANCE_PROFILE=mp4 bash "$root/scripts/acceptance_audio_export.sh" "$project" "$work" >/dev/null
cp -- "$work/export-mp4.mp4" "$work/after-edit.mp4"

python3 "$root/scripts/acceptance_full_production_check.py" \
  "$work/before-edit.mp4" "$work/after-edit.mp4" "$project" "$work"
