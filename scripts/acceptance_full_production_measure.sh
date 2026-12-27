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

# The byte-identity claims are made on the **lossless** profile. An MP4 export is
# lossy and its encoder may be hardware on one host and software on another, so two
# runs of the same project can differ by a code or two at an edge — that is the
# encoder, not the edit. FFV1 stores every pixel, so "this moment did not change"
# is a claim the file can actually support.
bash "$root/scripts/acceptance_audio_export.sh" "$project" "$work" >/dev/null
cp -- "$work/export-mkv.mkv" "$work/before-edit.mkv"

# Reopen through a session, the way the app does, and change one caption.
descriptor="$work/reopen.descriptor.json"
rm -f -- "$descriptor"
"$or" session serve --file "$project" --descriptor "$descriptor" --json >/dev/null 2>&1 &
server=$!
ready=0
deadline=$((SECONDS + 10))
while ((SECONDS < deadline)); do
  if [[ -s "$descriptor" ]]; then ready=1; break; fi
  sleep 0.05
done
if [[ "$ready" != 1 ]]; then
  echo "FAIL: session never published its descriptor within 10s" >&2
  kill "$server" 2>/dev/null || true
  wait "$server" 2>/dev/null || true
  exit 1
fi
python3 "$root/scripts/acceptance_full_production_edit.py" "$or" "$descriptor" "$work"
"$or" project save --attach "$descriptor" --json >/dev/null
kill "$server" 2>/dev/null || true
wait "$server" 2>/dev/null || true

# Export again: only the changed dependency should differ, and everything else has
# to be identical to the first export.
bash "$root/scripts/acceptance_audio_export.sh" "$project" "$work" >/dev/null
cp -- "$work/export-mkv.mkv" "$work/after-edit.mkv"

python3 "$root/scripts/acceptance_full_production_check.py" \
  "$work/before-edit.mkv" "$work/after-edit.mkv" "$project" "$work"
