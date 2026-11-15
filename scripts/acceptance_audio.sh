#!/usr/bin/env bash
# Acceptance project C — audio production, measured in the decoded file.
#
# A long timeline is where the timeline-time/source-time confusion lived: a clip
# at 0 s was audible and every clip after it was silent. This builds the shape
# that defect needed (cues at 0, 0.5, 2, 31.9, 32, 32.1, 60 and 300 s, a music bed
# on its own track, EQ and a compressor on one cue, a fade, and ducking) and then
# measures the exported file rather than trusting the timeline.
#
# Usage: bash scripts/acceptance_audio.sh [--keep]
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
or="$root/target/debug/or"
work="${OR_ACCEPTANCE_DIR:-$(mktemp -d)}"
ffmpeg="${FFMPEG:-$(command -v ffmpeg)}"
keep=0
[ "${1:-}" = "--keep" ] && keep=1

[ -x "$or" ] || { echo "FAIL: build the CLI first (cargo build -p or_cli)" >&2; exit 1; }
mkdir -p "$work"

# Eight half-second cues, each a different tone so a wrong placement is visible.
frequencies=(300 400 500 600 700 800 900 1000)
for index in 0 1 2 3 4 5 6 7; do
  "$ffmpeg" -y -v error -f lavfi -i "sine=frequency=${frequencies[$index]}:duration=0.5:sample_rate=48000" \
    -c:a pcm_s16le "$work/cue$index.wav"
done
# A music bed as long as the timeline, quiet, so ducking has something to duck
# and a missing cue is a gap in a continuous signal rather than plain silence.
"$ffmpeg" -y -v error -f lavfi -i "sine=frequency=180:duration=330:sample_rate=48000" \
  -af "volume=0.35" -c:a pcm_s16le "$work/bed.wav"

project="$work/acceptance-c.orproj"
rm -f -- "$project" "$work/.acceptance-c.orproj.or-recovery"
"$or" project create --file "$project" --name "Acceptance C" --json >/dev/null
"$or" timeline set-frame-rate --project "$project" --rate 30/1 --json >/dev/null
"$or" timeline set-canvas --project "$project" --width 1280 --height 720 --json >/dev/null

media() {
  # The library's page order is not insertion order, so the item is found by the
  # source it names rather than by being last.
  "$or" media add --project "$project" --source "$1" --json >/dev/null
  "$or" media list --project "$project" --json |
    python3 -c "
import json, sys
wanted = sys.argv[1].split('/')[-1]
for item in json.load(sys.stdin)['media_page']['items']:
    if item['source']['uri'].split('/')[-1] == wanted:
        print(item['id'])
        break
" "$1"
}
track() {
  "$or" timeline add-track --project "$project" --kind audio --json |
    python3 -c 'import json,sys;print(json.load(sys.stdin)["track_id"])'
}
place() { # track media at duration
  local out
  out=$("$or" timeline insert-clip --project "$project" --track "$1" --media "$2" \
    --at "$3" --source-start 0/1 --duration "$4" --json) || true
  printf '%s' "$out" | python3 -c '
import json, sys
payload = json.load(sys.stdin)
if "clip_id" in payload:
    print(payload["clip_id"])
else:
    sys.exit("insert failed: " + json.dumps(payload.get("error", payload)))
'
}

voice=$(track); music=$(track)
first_bed() {
  "$or" timeline clips --project "$project" --track "$music" --json |
    python3 -c 'import json,sys;print(json.load(sys.stdin)["timeline_clip_page_v2"]["items"][0]["clip_id"])'
}
cue=()
for index in 0 1 2 3 4 5 6 7; do cue+=("$(media "$work/cue$index.wav")"); done
bed=$(media "$work/bed.wav")

# The bed runs the whole length, so a cue that fails to reach the mix shows up as
# a gap in an otherwise continuous signal rather than as silence.
place "$music" "$bed" 0/1 330/1 >/dev/null

# Cues at the positions the defect needed. The three cues at 31.9/32.0/32.1 s
# overlap each other on purpose — that cluster is what a single-track mixer
# cannot express — so each gets its own track.
voice2=$(track); voice3=$(track); voice4=$(track)
place "$voice" "${cue[0]}" 0/1 1/2 >/dev/null
place "$voice" "${cue[1]}" 1/2 1/2 >/dev/null
place "$voice" "${cue[2]}" 2/1 1/2 >/dev/null
place "$voice2" "${cue[3]}" 319/10 1/2 >/dev/null
place "$voice3" "${cue[4]}" 32/1 1/2 >/dev/null
place "$voice4" "${cue[5]}" 321/10 1/2 >/dev/null
place "$voice" "${cue[6]}" 60/1 1/2 >/dev/null
place "$voice" "${cue[7]}" 300/1 1/2 >/dev/null

# Loudness on the cue at 60 s: +6 dB of low shelf and a 4:1 compressor.
#
# The page is not ordered by timeline position, so the clip is found by the time
# it starts: taking the last item addressed the 300 s cue instead, and the
# measurement could not tell the difference because both cues exist.
clip_at() { # track, numerator of the start in seconds
  "$or" timeline clips --project "$project" --track "$1" --json |
    python3 -c '
import json, sys
wanted = int(sys.argv[1])
for clip in json.load(sys.stdin)["timeline_clip_page_v2"]["items"]:
    start = clip["timeline_start"]
    if start["numerator"] * 1 == wanted * start["denominator"]:
        print(clip["clip_id"])
        break
' "$2"
}
late=$(clip_at "$voice" 60)
"$or" timeline set-clip-audio --project "$project" --clip "$late" \
  --eq-low-db 6000 --compressor-threshold-db -20 --compressor-ratio 400 \
  --compressor-makeup-db 3000 --json >/dev/null
# A 200 ms fade on the first cue, so a fade is proven to reach the file.
first=$(clip_at "$voice" 0)
"$or" timeline set-clip-audio --project "$project" --clip "$first" \
  --fade-in 1/5 --fade-out 1/5 --json >/dev/null
# Duck the music bed under the voice track by 12 dB: the bed clip is cut at every
# voice boundary, which is what makes the duck sample-accurate rather than a
# volume change somewhere in the neighbourhood.
"$or" timeline duck-clip --project "$project" --track "$music" \
  --clip "$(first_bed)" --voice-track "$voice" --duck-db -12 --json >/dev/null

# A cue with its head trimmed, so the project proves a trim keeps the sound at the
# right place rather than only that an untrimmed clip plays.
trim=$(clip_at "$voice" 2)
"$or" timeline trim-clip --project "$project" --clip "$trim" --edge start --to 21/10 --json >/dev/null

echo "== exported, then measured in the decoded file"
OR_ACCEPTANCE_DIR="$work" bash "$root/scripts/acceptance_audio_measure.sh" "$project" "$work"
status=$?

if [ "$keep" -eq 0 ]; then
  rm -rf -- "$work"
fi
exit "$status"
