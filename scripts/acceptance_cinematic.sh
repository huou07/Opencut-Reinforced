#!/usr/bin/env bash
# Acceptance project B — cinematic editing, measured in the delivered file.
#
# The shape a trailer has: several clips with speed ramps and freeze frames, a
# crop and a transform, film grain and glow, a grade, a whip-pan style cut, and
# sound design under it. The claims are the ones a cut has to keep — the clip
# count is what was asked for, the ramped clip is shorter than its source, the
# freeze holds one picture, and both output layouts agree.
#
# Usage: bash scripts/acceptance_cinematic.sh [--keep]
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
or="$root/target/debug/or"
work="${OR_ACCEPTANCE_DIR:-$(mktemp -d)}"
ffmpeg="${FFMPEG:-$(command -v ffmpeg)}"
keep=0
[ "${1:-}" = "--keep" ] && keep=1
mkdir -p "$work"

[ -x "$or" ] || { echo "FAIL: build the CLI first (cargo build -p or_cli)" >&2; exit 1; }

# Sources: four 6 s shots with a moving element, plus an impact and an ambience.
for i in 0 1 2 3; do
  case "$i" in
    0) colour=0x103050 ;; 1) colour=0x502010 ;; 2) colour=0x105030 ;; 3) colour=0x301040 ;;
  esac
  "$ffmpeg" -y -v error -f lavfi -i "color=c=$colour:s=960x540:d=6:r=30" \
    -f lavfi -i "color=c=0xE0E0E0:s=160x80:d=6:r=30" \
    -filter_complex "[0:v][1:v]overlay=x='(W-w)*t/6':y='(H-h)/2'" \
    -c:v libx264 -pix_fmt yuv420p -t 6 "$work/shot$i.mp4"
done
"$ffmpeg" -y -v error -f lavfi -i "sine=frequency=90:duration=1.2:sample_rate=48000" \
  -af "afade=t=out:st=0:d=1.2" -c:a pcm_s16le "$work/impact.wav"
"$ffmpeg" -y -v error -f lavfi -i "anoisesrc=d=20:c=pink:a=0.05:r=48000" \
  -c:a pcm_s16le "$work/ambience.wav"

project="$work/cinematic.orproj"
rm -f -- "$project" "$work/.cinematic.orproj.or-recovery"
"$or" project create --file "$project" --name "Acceptance B" --json >/dev/null
"$or" timeline set-frame-rate --project "$project" --rate 30/1 --json >/dev/null
"$or" timeline set-canvas --project "$project" --width 1920 --height 1080 --json >/dev/null

media() {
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
  "$or" timeline add-track --project "$project" --kind "$1" --json |
    python3 -c 'import json,sys;print(json.load(sys.stdin)["track_id"])'
}
clip() {
  "$or" timeline insert-clip --project "$project" --track "$1" --media "$2" \
    --at "$3" --source-start 0/1 --duration "$4" --json |
    python3 -c 'import json,sys;print(json.load(sys.stdin)["clip_id"])'
}

v=$(track video); va=$(track audio); vb=$(track audio)
shot=()
for i in 0 1 2 3; do shot+=("$(media "$work/shot$i.mp4")"); done
impact=$(media "$work/impact.wav")
ambience=$(media "$work/ambience.wav")

# Four cuts, 3 s each, with a cross dissolve entering the second and a diagonal
# wipe entering the third: two different transition families in one sequence.
c0=$(clip "$v" "${shot[0]}" 0/1 3/1)
c1=$(clip "$v" "${shot[1]}" 3/1 3/1)
c2=$(clip "$v" "${shot[2]}" 6/1 3/1)
c3=$(clip "$v" "${shot[3]}" 9/1 3/1)
"$or" timeline set-clip-visual --project "$project" --clip "$c1" \
  --transition-in cross_dissolve:1/2 --json >/dev/null
"$or" timeline set-clip-visual --project "$project" --clip "$c2" \
  --transition-in wipe_diagonal:1/2 --json >/dev/null

# A speed ramp on the second shot, a freeze on the third, a crop and a push-in on
# the fourth.
"$or" timeline set-clip-playback --project "$project" --clip "$c1" --rate 2/1 --json >/dev/null
"$or" timeline set-clip-playback --project "$project" --clip "$c2" --frozen true --json >/dev/null
"$or" timeline set-clip-visual --project "$project" --clip "$c3" \
  --crop-left 800 --crop-right 800 --crop-top 500 --crop-bottom 500 \
  --scale 1300 --x -120 --y 60 --json >/dev/null

# The look: grain, glow through a blur at low opacity is not available, so a
# vignette plus warmth plus a gentle sharpen is what this build can grade with.
"$or" timeline set-clip-visual --project "$project" --clip "$c0" \
  --temperature 250 --vignette 1200 --sharpen-amount 400 --sharpen-radius 2000 --json >/dev/null
"$or" timeline set-clip-visual --project "$project" --clip "$c3" \
  --exposure -500 --contrast 1200 --vignette 1800 --json >/dev/null

# Sound design: continuous ambience, an impact under the first cut, and the
# ambience ducked where the impact lands.
a=$(clip "$va" "$ambience" 0/1 12/1)
i0=$(clip "$vb" "$impact" 3/1 1/1)
clip "$vb" "$impact" 9/1 1/1 >/dev/null
"$or" timeline duck-clip --project "$project" --track "$va" --clip "$a" \
  --voice-track "$vb" --duck-db -9 --json >/dev/null
"$or" timeline set-clip-audio --project "$project" --clip "$i0" \
  --compressor-threshold-db -18 --compressor-ratio 400 --eq-low-db 6000 --json >/dev/null

echo "== exported, then measured"
OR_ACCEPTANCE_DIR="$work" bash "$root/scripts/acceptance_cinematic_measure.sh" "$project" "$work"
status=$?
if [ "$keep" -eq 0 ]; then
  rm -rf -- "$work"
fi
exit "$status"
