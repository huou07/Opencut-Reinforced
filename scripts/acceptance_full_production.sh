#!/usr/bin/env bash
# Acceptance project E — the full production, one project holding every pillar.
#
# The success definition the mission states in one sentence: a user can open OR,
# create and edit a real video project, finish it, save, reopen and export a video
# that meets expectations. This builds one project with video, stills, text,
# captions, animation, effects, transitions, music, voice-over, ambience and sound
# effects, then checks that it survives a save/reopen, that its parts are still
# individually editable, and that the export carries them.
#
# Usage: bash scripts/acceptance_full_production.sh [--keep]
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
or="$root/target/debug/or"
work="${OR_ACCEPTANCE_DIR:-$(mktemp -d)}"
ffmpeg="${FFMPEG:-$(command -v ffmpeg)}"
keep=0
[ "${1:-}" = "--keep" ] && keep=1
mkdir -p "$work"

[ -x "$or" ] || { echo "FAIL: build the CLI first (cargo build -p or_cli)" >&2; exit 1; }

# Media: four 4 s shots, three stills, a title card still, voice cues, music and
# two sound effects.
for i in 0 1 2 3; do
  case "$i" in
    0) colour=0x183058 ;; 1) colour=0x581818 ;; 2) colour=0x185830 ;; 3) colour=0x301858 ;;
  esac
  "$ffmpeg" -y -v error -f lavfi -i "color=c=$colour:s=1280x720:d=4:r=30" \
    -f lavfi -i "color=c=0xF0F0F0:s=140x70:d=4:r=30" \
    -filter_complex "[0:v][1:v]overlay=x='(W-w)*t/4':y='(H-h)/2'" \
    -c:v libx264 -pix_fmt yuv420p -t 4 "$work/shot$i.mp4"
done
for i in 0 1 2; do
  "$ffmpeg" -y -v error -f lavfi -i "color=c=0x$(printf '%02X' $((i * 70 + 30)))C0A0:s=640x360" \
    -frames:v 1 "$work/still$i.png"
done
for i in 1 2 3; do
  "$ffmpeg" -y -v error -f lavfi -i "sine=frequency=$((200 * i)):duration=2:sample_rate=48000" \
    -af "volume=0.5" -c:a pcm_s16le "$work/voice$i.wav"
done
"$ffmpeg" -y -v error -f lavfi -i "sine=frequency=140:duration=16:sample_rate=48000" \
  -af "volume=0.3" -c:a pcm_s16le "$work/music.wav"
"$ffmpeg" -y -v error -f lavfi -i "anoisesrc=d=16:c=pink:a=0.04:r=48000" \
  -c:a pcm_s16le "$work/ambience.wav"
"$ffmpeg" -y -v error -f lavfi -i "sine=frequency=80:duration=0.5:sample_rate=48000" \
  -af "afade=t=out:st=0:d=0.5" -c:a pcm_s16le "$work/impact.wav"

project="$work/full.orproj"
rm -f -- "$project" "$work/.full.orproj.or-recovery"
"$or" project create --file "$project" --name "Acceptance E" --json >/dev/null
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

v1=$(track video); v2=$(track video); t1=$(track text)
a_voice=$(track audio); a_music=$(track audio); a_ambience=$(track audio); a_sfx=$(track audio)

shots=()
for i in 0 1 2 3; do shots+=("$(media "$work/shot$i.mp4")"); done
stills=()
for i in 0 1 2; do stills+=("$(media "$work/still$i.png")"); done
music=$(media "$work/music.wav")
ambience=$(media "$work/ambience.wav")
impact=$(media "$work/impact.wav")
voice=()
for i in 1 2 3; do voice+=("$(media "$work/voice$i.wav")"); done

# Picture: four cuts, two transitions, a picture-in-picture still, a title and
# captions, which is what a finished piece looks like.
clip "$v1" "${shots[0]}" 0/1 4/1 >/dev/null
c1=$(clip "$v1" "${shots[1]}" 4/1 4/1)
c2=$(clip "$v1" "${shots[2]}" 8/1 4/1)
c3=$(clip "$v1" "${shots[3]}" 12/1 4/1)
"$or" timeline set-clip-visual --project "$project" --clip "$c1" \
  --transition-in cross_dissolve:1/2 --json >/dev/null
"$or" timeline set-clip-visual --project "$project" --clip "$c2" \
  --transition-in wipe_diagonal:1/2 --json >/dev/null
"$or" timeline set-clip-visual --project "$project" --clip "$c3" \
  --transition-in iris_circle:1/2 --json >/dev/null

pip=$(clip "$v2" "${stills[0]}" 1/2 3/1)
"$or" timeline set-clip-visual --project "$project" --clip "$pip" \
  --scale 300 --x 400 --y 260 --mask ellipse --mask-width 8000 --mask-height 8000 \
  --mask-feather 800 --blend screen --opacity 9000 --json >/dev/null
still=$(clip "$v2" "${stills[1]}" 9/1 2/1)
"$or" timeline set-clip-visual --project "$project" --clip "$still" \
  --blend multiply --opacity 6000 --exposure 500 --json >/dev/null

title=$("$or" timeline insert-text --project "$project" --track "$t1" --at 1/2 --duration 3/1 \
  --text "ACCEPTANCE E" --json | python3 -c 'import json,sys;print(json.load(sys.stdin)["clip_id"])')
"$or" timeline set-text --project "$project" --track "$t1" --clip "$title" \
  --size-pt 108 --color '#FFFFFF' --offset-y -280 --json >/dev/null

printf '1\n00:00:01,000 --> 00:00:03,500\nthe whole production in one project\n' > "$work/cues.srt"
# Caption import creates its own caption track, which is the documented behaviour:
# a cue list is a track, not a set of clips appended to one.
"$or" timeline import-captions --project "$project" --file "$work/cues.srt" --json >/dev/null

# Audio: music under everything, ambience for the middle, three voice cues and an
# impact, with the music ducked under the voice track.
# The music runs the whole piece and the ambience sits under its middle, so they
# need separate tracks: a track holds one piece of audio at a time, and asking for
# two overlapping clips on one is refused for that reason.
m=$(clip "$a_music" "$music" 0/1 16/1)
clip "$a_ambience" "$ambience" 4/1 8/1 >/dev/null
v1c=$(clip "$a_voice" "${voice[0]}" 2/1 2/1)
clip "$a_voice" "${voice[1]}" 6/1 2/1 >/dev/null
clip "$a_voice" "${voice[2]}" 10/1 2/1 >/dev/null
s0=$(clip "$a_sfx" "$impact" 4/1 1/2)
clip "$a_sfx" "$impact" 12/1 1/2 >/dev/null
"$or" timeline duck-clip --project "$project" --track "$a_music" --clip "$m" \
  --voice-track "$a_voice" --duck-db -10 --json >/dev/null
"$or" timeline set-clip-audio --project "$project" --clip "$v1c" \
  --eq-low-db 3000 --compressor-threshold-db -18 --compressor-ratio 300 --json >/dev/null
"$or" timeline set-clip-audio --project "$project" --clip "$s0" --gain-millidecibels -4000 --json >/dev/null

# Animation: the last cut pushes in, so the project carries a keyframed channel.
"$or" timeline add-keyframe --project "$project" --clip "$c3" --channel scale_x \
  --at 0/1 --value 1000 --json >/dev/null
"$or" timeline add-keyframe --project "$project" --clip "$c3" --channel scale_x \
  --at 4/1 --value 1180 --json >/dev/null

echo "== saved, reopened, edited again, exported"
OR_ACCEPTANCE_DIR="$work" bash "$root/scripts/acceptance_full_production_measure.sh" "$project" "$work"
status=$?
if [ "$keep" -eq 0 ]; then
  rm -rf -- "$work"
fi
exit "$status"
