#!/usr/bin/env bash
# Acceptance project A — professional compositing, end to end.
#
# Builds a project with four video layers, six stills, a title, a blend mode, a
# mask, a grade and a transition; exports it through the real pipeline twice (the
# RGBA readback and the NV12 path); and asserts the composite's own pixels. This
# is the check that says OR can composite, not that it has the fields.
#
# Usage: bash scripts/acceptance_compositing.sh [--keep]
#
# Needs a debug `or` (cargo build -p or_cli), a release or_app_bridge test binary
# (cargo build --release -p or_app_bridge --tests) and FFmpeg with libx264.
set -euo pipefail

# shellcheck source-path=SCRIPTDIR source=acceptance-common.sh
source "$(dirname -- "${BASH_SOURCE[0]}")/acceptance-common.sh"
require_ffmpeg

# Media: four 4 s sources with one moving block each, and six flat stills.
for i in 0 1 2 3; do
  case "$i" in
    0) colour=0x2050C0 ;; 1) colour=0xC03020 ;; 2) colour=0x20A040 ;; 3) colour=0xA020A0 ;;
  esac
  "$ffmpeg" -y -v error -f lavfi -i "color=c=$colour:s=640x360:d=4:r=30" \
    -f lavfi -i "color=c=white:s=120x60:d=4:r=30" \
    -filter_complex "[0:v][1:v]overlay=x='(W-w)*t/4':y='(H-h)/2'" \
    -c:v libx264 -pix_fmt yuv420p -t 4 "$work/src$i.mp4"
done
for i in 0 1 2 3 4 5; do
  "$ffmpeg" -y -v error -f lavfi -i "color=c=0x$(printf '%02X' $((i * 40 + 20)))9060:s=320x240" \
    -frames:v 1 "$work/img$i.png"
done

project="$work/acceptance-a.orproj"
rm -f -- "$project" "$work/.acceptance-a.orproj.or-recovery"
"$or" project create --file "$project" --name "Acceptance A" --json >/dev/null
"$or" timeline set-frame-rate --project "$project" --rate 30/1 --json >/dev/null
"$or" timeline set-canvas --project "$project" --width 1920 --height 1080 --json >/dev/null

media() {
  "$or" media add --project "$project" --source "$1" --json >/dev/null
  "$or" media list --project "$project" --json |
    python3 -c 'import json,sys;print(json.load(sys.stdin)["media_page"]["items"][-1]["id"])'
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

src=()
for i in 0 1 2 3; do src+=("$(media "$work/src$i.mp4")"); done
img=()
for i in 0 1 2 3 4 5; do img+=("$(media "$work/img$i.png")"); done

v0=$(track video); v1=$(track video); v2=$(track video); v3=$(track video); vt=$(track text)

# Base: two 4 s clips meeting at 4 s, with a cross dissolve entering the second.
clip "$v0" "${src[0]}" 0/1 4/1 >/dev/null
base1=$(clip "$v0" "${src[1]}" 4/1 4/1)
"$or" timeline set-clip-visual --project "$project" --clip "$base1" \
  --transition-in cross_dissolve:1/2 --json >/dev/null
# Layer 2: picture-in-picture at 35 % in the upper right.
#
# `--y` is NEGATIVE for up: `y_milli_canvas` is a screen measurement and is
# POSITIVE DOWN (docs/specs/features/effects-audio/spec.md, and the placement
# presets in apps/or_app/lib/screens/clip_layout_presets.dart agree —
# cornerTopRight is -250, cornerBottomRight is +250). This script said `--y 250`
# while its own sample point was 240 px ABOVE centre, so the two disagreed; it
# read as passing because the release test binary in `target/` predated the
# commit that made the sign match the document.
for at in 0/1 4/1; do
  c=$(clip "$v1" "${src[2]}" "$at" 4/1)
  "$or" timeline set-clip-visual --project "$project" --clip "$c" \
    --scale 350 --x 300 --y -250 --json >/dev/null
done
# Layer 3: multiply at 60 % with a warm grade over everything below.
for at in 0/1 4/1; do
  c=$(clip "$v2" "${src[3]}" "$at" 4/1)
  "$or" timeline set-clip-visual --project "$project" --clip "$c" \
    --blend multiply --opacity 6000 --temperature 250 --json >/dev/null
done
# Layer 4: six stills, one a second, each an ellipse mask at 25 %.
for i in 0 1 2 3 4 5; do
  c=$(clip "$v3" "${img[$i]}" "$i/1" 1/1)
  "$or" timeline set-clip-visual --project "$project" --clip "$c" \
    --scale 250 --mask ellipse --mask-width 6000 --mask-height 6000 \
    --mask-feather 1200 --opacity 7000 --json >/dev/null
done
# A title over the first scene.
title=$("$or" timeline insert-text --project "$project" --track "$vt" --at 1/2 --duration 5/2 \
  --text "ACCEPTANCE A" --json | python3 -c 'import json,sys;print(json.load(sys.stdin)["clip_id"])')
"$or" timeline set-text --project "$project" --track "$vt" --clip "$title" \
  --size-pt 96 --color '#FFFFFF' --offset-y -300 --json >/dev/null

# A second, minimal project for the animation claim. A layer's motion inside the
# composite cannot be measured by the frame's ink centre — the base video fills the
# frame, so the centre is the frame's — and measuring it needs a picture where the
# animated layer is the only ink.
animation="$work/animation.orproj"
rm -f -- "$animation" "$work/.animation.orproj.or-recovery"
"$or" project create --file "$animation" --name "Animation" --json >/dev/null
"$or" timeline set-frame-rate --project "$animation" --rate 30/1 --json >/dev/null
"$or" timeline set-canvas --project "$animation" --width 640 --height 360 --json >/dev/null
atrack=$("$or" timeline add-track --project "$animation" --kind video --json |
  python3 -c 'import json,sys;print(json.load(sys.stdin)["track_id"])')
"$or" media add --project "$animation" --source "$work/img0.png" --json >/dev/null
amedia=$("$or" media list --project "$animation" --json |
  python3 -c 'import json,sys;print(json.load(sys.stdin)["media_page"]["items"][0]["id"])')
aclip=$("$or" timeline insert-clip --project "$animation" --track "$atrack" --media "$amedia" \
  --at 0/1 --source-start 0/1 --duration 3/1 --json |
  python3 -c 'import json,sys;print(json.load(sys.stdin)["clip_id"])')
"$or" timeline set-clip-visual --project "$animation" --clip "$aclip" --scale 300 --json >/dev/null
"$or" timeline add-keyframe --project "$animation" --clip "$aclip" --channel x \
  --at 0/1 --value -400 --json >/dev/null
"$or" timeline add-keyframe --project "$animation" --clip "$aclip" --channel x \
  --at 3/1 --value 400 --json >/dev/null

echo "== exported twice, comparing the two output layouts"
default_lib="$HOME/Library/Caches/OpencutReinforced/ffmpeg-8.1.3-macos-image-support/ffmpeg-install/lib"
OR_FFMPEG_LIB_DIR="${OR_FFMPEG_LIB_DIR:-$default_lib}" \
  python3 "$root/scripts/acceptance_compositing.py" "$project" "$work" "$animation"
status=$?
if [ "$keep" -eq 0 ]; then
  rm -rf -- "$work"
fi
exit "$status"
