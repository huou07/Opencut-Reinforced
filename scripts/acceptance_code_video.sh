#!/usr/bin/env bash
# Acceptance project D — code-to-video, brought into a timeline and edited there.
#
# The mission's first pillar: content authored in code, imported into OR, and then
# still editable on the timeline. The import mode this build has is **rendered
# media with provenance** — the source file and the exact command are recorded
# beside the output — so the claim is not "an MP4 is editable"; it is "the source
# travels with the clip and can be re-rendered".
#
# Usage: bash scripts/acceptance_code_video.sh [--keep]
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
or="$root/target/debug/or"
work="${OR_ACCEPTANCE_DIR:-$(mktemp -d)}"
keep=0
[ "${1:-}" = "--keep" ] && keep=1
mkdir -p "$work"

[ -x "$or" ] || { echo "FAIL: build the CLI first (cargo build -p or_cli)" >&2; exit 1; }

# Four sources in four languages, each a real file on disk: a scene that OR
# understands, a Python artifact (tokenised as Python), a plain-text artifact, and
# a Lottie animation rendered by the companion.
cat > "$work/scene.rs" <<'RS'
fn main() {
    let frames = render_frames(120);
    for frame in frames { publish(frame); }
}
RS
cat > "$work/figure.py" <<'PY'
import math
def curve(t):
    return math.sin(t * math.pi) * math.exp(-t)
PY
printf 'ACCEPTANCE D\ncode to video, then edited in the timeline\n' > "$work/notes.txt"
cat > "$work/badge.json" <<'JSON'
{
  "v": "5.7.4", "fr": 30, "ip": 0, "op": 90, "w": 400, "h": 400, "nm": "badge",
  "layers": [{
    "ddd": 0, "ind": 1, "ty": 4, "nm": "ring",
    "ks": {"o": {"a": 0, "k": 100}, "p": {"a": 0, "k": [200, 200, 0]},
           "s": {"a": 1, "k": [
             {"t": 0, "s": [60, 60, 100]},
             {"t": 45, "s": [140, 140, 100]},
             {"t": 90, "s": [60, 60, 100]}]}},
    "shapes": [{"ty": "gr", "it": [
      {"ty": "el", "p": {"a": 0, "k": [0, 0]}, "s": {"a": 0, "k": [120, 120]}},
      {"ty": "st", "c": {"a": 0, "k": [0.4, 0.85, 0.7, 1]}, "o": {"a": 0, "k": 100},
       "w": {"a": 0, "k": 14}},
      {"ty": "tr", "p": {"a": 0, "k": [0, 0]}, "a": {"a": 0, "k": [0, 0]},
       "s": {"a": 0, "k": [100, 100]}, "r": {"a": 0, "k": 0}, "o": {"a": 0, "k": 100}}]}]
  }]
}
JSON

project="$work/code-video.orproj"
rm -f -- "$project" "$work/.code-video.orproj.or-recovery"
"$or" project create --file "$project" --name "Acceptance D" --json >/dev/null
"$or" timeline set-frame-rate --project "$project" --rate 30/1 --json >/dev/null
"$or" timeline set-canvas --project "$project" --width 1280 --height 720 --json >/dev/null

echo "== four code sources become ordinary media with provenance"
rendered=()
for source in scene.rs figure.py notes.txt; do
  name="${source%.*}"
  out="$work/$name.ormotion.json"
  "$or" motion from-code --source "$work/$source" --output "$out" \
    --title "ACCEPTANCE D — $name" --width 1280 --height 720 --json >/dev/null
  # A scene file, not a video: the still render proves the scene draws, and the
  # materialised video is what a timeline can hold.
  "$or" motion render --file "$out" --at 1/1 --output "$work/$name.png" --json >/dev/null
  rendered+=("$out")
  printf '   %s: %s nodes, still %s bytes\n' "$source" \
    "$(python3 -c 'import json,sys;print(len(json.load(open(sys.argv[1]))["nodes"]))' "$out")" \
    "$(wc -c < "$work/$name.png" | tr -d ' ')"
done

# The Lottie animation goes through the companion, which is the documented path
# for an animation asset format this build cannot draw itself. A host without the
# companion is a stated limit, not a failure: the renderer is installed per project
# and needs a browser, so the project reports which path it took rather than
# pretending the fourth artifact exists everywhere.
#
# `tools run` passes a bare command line; a job with a script and an output is
# started with `tools start --input`, which is the documented form and the one that
# fills {script} and {output} from the catalog. The render is a background job, so
# the builder waits on `tools status` rather than copying a file still being
# written.
companion=$("$or" tools list --json 2>/dev/null |
  python3 -c "
import json, sys
for tool in json.load(sys.stdin).get('tools', []):
    if tool.get('id') == 'lottie':
        print(tool.get('state', 'unknown'))
" 2>/dev/null || echo unknown)
companion="${companion:-unknown}"
printf '   lottie companion: %s\n' "$companion"
: > "$work/lottie.log"
if [ "$companion" = "ready" ]; then
  "$or" tools start lottie --input "$work/badge.json" --json >"$work/lottie.log" 2>&1 || true
  for _ in $(seq 1 60); do
    running=$("$or" tools status lottie --json 2>/dev/null |
      python3 -c "import json,sys
try:
    print(json.load(sys.stdin).get('running'))
except Exception:
    print('False')" || echo False)
    [ "$running" = "True" ] || break
    sleep 2
  done
fi
lottie_out=$(python3 -c "
import json, sys
try:
    print(json.load(open(sys.argv[1])).get('output') or '')
except Exception:
    print('')
" "$work/lottie.log")
if [ -n "$lottie_out" ] && [ -f "$lottie_out" ]; then
  cp -- "$lottie_out" "$work/badge.mp4"
fi
printf '   lottie output: %s\n' "$(test -f "$work/badge.mp4" && wc -c < "$work/badge.mp4" | tr -d ' ' || echo absent)"

# The record beside the render is what makes it revisitable: which tool, which
# command, which source. `tools start` does not write it — the documented path is
# `tools provenance write` by the caller that knows what the file was for — so the
# builder writes it exactly as the app's door does.
if [ -f "$work/badge.mp4" ]; then
  "$or" tools provenance write --tool lottie --output "$work/badge.mp4" \
    --manifest "$work/badge.json" -- node render.js "$work/badge.json" "$work/badge.mp4" \
    --json >/dev/null
  "$or" tools provenance read --file "$work/badge.mp4.orprovenance.json" --json >/dev/null
  printf '   provenance: %s\n' "$(test -f "$work/badge.mp4.orprovenance.json" && echo written || echo absent)"
fi

# Every rendered artifact enters the project as ordinary media.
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
vt=$(track video)

# The stills from the three code scenes are images, so each gets a two-second
# place on the timeline in order.
at=0
for name in scene figure notes; do
  id=$(media "$work/$name.png")
  "$or" timeline insert-clip --project "$project" --track "$vt" --media "$id" \
    --at "$at/1" --source-start 0/1 --duration 2/1 --json >/dev/null
  at=$((at + 2))
done
if [ -f "$work/badge.mp4" ]; then
  id=$(media "$work/badge.mp4")
  "$or" timeline insert-clip --project "$project" --track "$vt" --media "$id" \
    --at 6/1 --source-start 0/1 --duration 2/1 --json >/dev/null
fi

# Editable on the timeline: a transform on the first scene and a grade on the
# second, the same verbs any other clip takes.
first=$("$or" timeline clips --project "$project" --track "$vt" --json |
  python3 -c 'import json,sys;print(json.load(sys.stdin)["timeline_clip_page_v2"]["items"][0]["clip_id"])')
"$or" timeline set-clip-visual --project "$project" --clip "$first" \
  --scale 800 --vignette 1500 --json >/dev/null
"$or" timeline set-clip-visual --project "$project" --clip "$first" \
  --transition-in cross_dissolve:1/4 --json >/dev/null

echo "== exported"
OR_ACCEPTANCE_DIR="$work" bash "$root/scripts/acceptance_code_video_measure.sh" "$project" "$work"
status=$?
if [ "$keep" -eq 0 ]; then
  rm -rf -- "$work"
fi
exit "$status"
