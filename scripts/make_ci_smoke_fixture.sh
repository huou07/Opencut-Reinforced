#!/usr/bin/env bash
# Builds the reusable 100% synthetic 1-second CI smoke fixture.
#
# Usage: scripts/make_ci_smoke_fixture.sh [--out DIR] [--or PATH]
#
# All media is generated locally with FFmpeg/Python; no user project or
# third-party media is copied. The project uses only project-relative media
# sources so the directory can be moved to any OS.
set -euo pipefail

script_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
repo_root="$(cd -- "$script_dir/.." && pwd)"
out="$repo_root/fixtures/ci-smoke-1s"
or_bin="${OR_BIN:-}"

while (( $# )); do
  case "$1" in
    --out) out="${2:?--out needs a path}"; shift 2 ;;
    --or) or_bin="${2:?--or needs a path}"; shift 2 ;;
    -h|--help) sed -n '2,10p' "${BASH_SOURCE[0]}"; exit 0 ;;
    *) echo "usage: $0 [--out DIR] [--or PATH]" >&2; exit 2 ;;
  esac
done

if [[ -z "$or_bin" ]]; then
  if [[ -x "$repo_root/apps/or_app/build/linux/x64/release/bundle/or" ]]; then
    or_bin="$repo_root/apps/or_app/build/linux/x64/release/bundle/or"
  elif [[ -x /opt/opencut-reinforced/or ]]; then
    or_bin="/opt/opencut-reinforced/or"
  else
    or_bin="$(command -v or || true)"
  fi
fi
[[ -x "$or_bin" ]] || { echo "missing or binary; pass --or PATH" >&2; exit 1; }
ffmpeg="${FFMPEG_BIN:-$(command -v ffmpeg || true)}"
[[ -x "$ffmpeg" ]] || ffmpeg="/opt/opencut-reinforced/ffmpeg"
[[ -x "$ffmpeg" ]] || { echo "missing ffmpeg; set FFMPEG_BIN" >&2; exit 1; }
command -v python3 >/dev/null || { echo "missing python3" >&2; exit 1; }

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
project_dir="$work/ci-smoke-1s"
media="$project_dir/media"
mkdir -p "$media"

# --- 100% synthetic media ---------------------------------------------------
"$ffmpeg" -hide_banner -loglevel error -y \
  -f lavfi -i "testsrc2=s=640x360:r=30:d=1" \
  -c:v libx264 -preset veryfast -crf 30 -pix_fmt yuv420p -g 15 \
  -movflags +faststart "$media/video_a.mp4"
"$ffmpeg" -hide_banner -loglevel error -y \
  -f lavfi -i "testsrc2=s=640x360:r=30:d=1,hue=h=110:s=1.2" \
  -c:v libx264 -preset veryfast -crf 30 -pix_fmt yuv420p -g 15 \
  -movflags +faststart "$media/video_b.mp4"
"$ffmpeg" -hide_banner -loglevel error -y \
  -f lavfi -i "testsrc2=s=320x180:r=30:d=1,hue=h=240" \
  -c:v libx264 -preset veryfast -crf 30 -pix_fmt yuv420p -g 15 \
  -movflags +faststart "$media/video_pip.mp4"

python3 - "$media" <<'PY'
import math, struct, sys, wave, zlib
from pathlib import Path

media = Path(sys.argv[1])

# PNG still with real alpha (transparent corners, coloured disc + bar).
w = h = 192
rows = bytearray()
for y in range(h):
    rows.append(0)
    for x in range(w):
        dx, dy = x - w / 2, y - h / 2
        inside = dx * dx + dy * dy <= 72 * 72
        bar = 40 <= x <= 84 and 36 <= y <= 156
        if inside:
            r = int(40 + 180 * (x / w))
            g = int(140 + 80 * (y / h))
            b = 240
            a = 255
        elif bar:
            r, g, b, a = 255, 170, 30, 230
        else:
            r = g = b = a = 0
        rows += bytes((r, g, b, a))

def chunk(kind, data):
    payload = struct.pack(">I", len(data)) + kind + data
    return payload + struct.pack(">I", zlib.crc32(kind + data) & 0xFFFFFFFF)

png = (
    b"\x89PNG\r\n\x1a\n"
    + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 6, 0, 0, 0))
    + chunk(b"IDAT", zlib.compress(bytes(rows), 6))
    + chunk(b"IEND", b"")
)
(media / "image_alpha.png").write_bytes(png)

rate = 48000
seconds = 1.0
n = int(rate * seconds)

def write_wav(name, frames):
    with wave.open(str(media / name), "w") as wav:
        wav.setnchannels(2)
        wav.setsampwidth(2)
        wav.setframerate(rate)
        data = bytearray()
        for left, right in frames:
            data += struct.pack("<hh", max(-32767, min(32767, int(left))), max(-32767, min(32767, int(right))))
        wav.writeframes(bytes(data))

# Music bed: gentle A-minor chord with slow decay.
music = []
for i in range(n):
    t = i / rate
    env = 0.28 * (0.55 + 0.45 * math.exp(-1.8 * t))
    s = env * (math.sin(2 * math.pi * 220 * t) + 0.6 * math.sin(2 * math.pi * 330 * t) + 0.4 * math.sin(2 * math.pi * 440 * t)) / 2.0
    music.append((s * 32767, s * 32767))
write_wav("audio_music.wav", music)

# Voice-like synthetic bursts at ~4 syllables/sec (formant-ish tones).
voice = []
for i in range(n):
    t = i / rate
    syllable = max(0.0, math.sin(2 * math.pi * 4.0 * t)) ** 0.6
    f0 = 150.0 + 18.0 * math.sin(2 * math.pi * 1.3 * t)
    s = 0.38 * syllable * (
        0.55 * math.sin(2 * math.pi * f0 * t)
        + 0.28 * math.sin(2 * math.pi * 2 * f0 * t)
        + 0.17 * math.sin(2 * math.pi * 820 * t)
    )
    voice.append((s * 32767, s * 0.9 * 32767))
write_wav("audio_voice.wav", voice)

# SFX: short deterministic noise/chirp whoosh around 0.55–0.95 s.
sfx = []
for i in range(n):
    t = i / rate
    if 0.5 <= t <= 0.98:
        p = (t - 0.5) / 0.48
        env = 0.55 * math.sin(math.pi * p) ** 1.5
        carrier = 880 + 520 * p
        noise = math.sin(2 * math.pi * carrier * t) * 0.55 + math.sin(
            2 * math.pi * (carrier * 1.51 + 90 * math.sin(2 * math.pi * 11 * t)) * t
        ) * 0.2
        s = env * noise
    else:
        s = 0.0
    sfx.append((s * 32767, s * 0.8 * 32767))
write_wav("audio_sfx.wav", sfx)
PY

# --- 3D scene (primitive box + sphere, object + camera motion) --------------
scene="$media/scene3d.or3d"
"$or_bin" 3d scaffold --preset empty --output "$scene" \
  --name "CI Smoke 3D" --width 640 --height 360 --fps 30 --duration-ms 1000 --json >/dev/null
"$or_bin" 3d object-add --file "$scene" --id cube --kind box \
  --position -1.2,1.1,0 --rotation 0,0,0 --scale 1.3,1.3,1.3 \
  --color 0.92,0.36,0.16 --metallic 0.35 --roughness 0.32 --json >/dev/null
"$or_bin" 3d object-add --file "$scene" --id orb --kind sphere \
  --position 1.6,1.15,-0.4 --scale 0.9,0.9,0.9 \
  --color 0.18,0.62,0.96 --metallic 0.55 --roughness 0.24 --json >/dev/null
"$or_bin" 3d animation-set --file "$scene" --id cube --keyframes '[
  {"at_ms":0,"position":[-1.2,1.1,0],"rotation":[0,0,0],"easing":"linear"},
  {"at_ms":1000,"position":[1.1,1.3,0],"rotation":[0,160,20],"easing":"ease_in_out"}
]' --json >/dev/null
"$or_bin" 3d animation-set --file "$scene" --id orb --keyframes '[
  {"at_ms":0,"position":[1.6,1.15,-0.4],"scale":[0.9,0.9,0.9],"easing":"linear"},
  {"at_ms":1000,"position":[0.4,1.6,-0.9],"scale":[1.15,1.15,1.15],"easing":"ease_out"}
]' --json >/dev/null
"$or_bin" 3d camera-set --file "$scene" --spec '{
  "fov_degrees":45.0,
  "keyframes":[
    {"at_ms":0,"position":[0.0,2.2,6.6],"target":[0.0,1.0,0.0],"fov_degrees":45.0,"easing":"linear"},
    {"at_ms":1000,"position":[1.4,2.0,5.9],"target":[0.0,1.0,0.0],"fov_degrees":43.0,"easing":"ease_in_out"}
  ]
}' --json >/dev/null
"$or_bin" 3d validate --file "$scene" --json | python3 -c 'import json,sys; d=json.load(sys.stdin); assert d["valid"] and d["complete"], d'

# --- project -----------------------------------------------------------------
project="$project_dir/ci-smoke-1s.orproj"
"$or_bin" project create --file "$project" --name "OR CI Smoke Fixture 1s" --json >/dev/null
"$or_bin" timeline set-frame-rate --project "$project" --rate 30/1 --json >/dev/null
"$or_bin" timeline set-canvas --project "$project" --width 640 --height 360 --json >/dev/null

for src in video_a.mp4 video_b.mp4 video_pip.mp4 image_alpha.png audio_music.wav audio_voice.wav audio_sfx.wav; do
  "$or_bin" media add --project "$project" --source "$media/$src" --json >/dev/null
done
"$or_bin" 3d add --project "$project" --file "$scene" --json >/dev/null

media_id_for() {
  "$or_bin" media list --project "$project" --json |
    python3 -c 'import json,sys
suffix=sys.argv[1]
items=json.load(sys.stdin)["media_page"]["items"]
if suffix=="scene3d.or3d":
    print(next(m["id"] for m in items if m.get("source",{}).get("kind")=="scene3d"))
else:
    print(next(m["id"] for m in items if str(m.get("source",{}).get("uri","")).endswith(suffix)))' "$1"
}
track_id() {
  "$or_bin" timeline tracks --project "$project" --json |
    python3 -c 'import json,sys
kind=sys.argv[1]; index=int(sys.argv[2])
ids=[t["track_id"] for t in json.load(sys.stdin)["timeline_tracks_v2"] if t["kind"]==kind]
print(ids[index])' "$1" "$2"
}
json_field() {
  python3 -c 'import json,sys; print(json.load(sys.stdin)[sys.argv[1]])' "$1"
}

for _ in 1 2 3 4 5; do "$or_bin" timeline add-track --project "$project" --kind video --json >/dev/null; done
for _ in 1 2 3; do "$or_bin" timeline add-track --project "$project" --kind audio --json >/dev/null; done
"$or_bin" timeline add-track --project "$project" --kind text --json >/dev/null
"$or_bin" timeline add-track --project "$project" --kind caption --json >/dev/null

v0=$(track_id video 0); v1=$(track_id video 1); v2=$(track_id video 2)
v3=$(track_id video 3); v4=$(track_id video 4)
a0=$(track_id audio 0); a1=$(track_id audio 1); a2=$(track_id audio 2)
t0=$(track_id text 0); c0=$(track_id caption 0)

video_a=$(media_id_for video_a.mp4)
video_b=$(media_id_for video_b.mp4)
video_pip=$(media_id_for video_pip.mp4)
image_alpha=$(media_id_for image_alpha.png)
scene3d=$(media_id_for scene3d.or3d)
music=$(media_id_for audio_music.wav)
voice=$(media_id_for audio_voice.wav)
sfx=$(media_id_for audio_sfx.wav)

# V1 base: clip A 0.0–0.6 s with grade/curves/blur; clip B 0.4–1.0 s overlaps
# and enters with a cross dissolve (cut/transition around 0.4–0.6 s).
clip_a=$("$or_bin" timeline insert-clip --project "$project" --track "$v0" --media "$video_a" \
  --at 0/1 --source-start 0/1 --duration 3/5 --json | json_field clip_id)
"$or_bin" timeline set-clip-visual --project "$project" --clip "$clip_a" \
  --brightness 450 --contrast 350 --saturation 750 --exposure 180 --temperature 280 \
  --blur-radius 1500 --curve-master '0:0,128:146,255:255' --curve-blue '0:8,128:128,255:250' \
  --transition-out fade_through_black:1/10 --json >/dev/null

clip_b=$("$or_bin" timeline insert-clip --project "$project" --track "$v1" --media "$video_b" \
  --at 2/5 --source-start 0/1 --duration 3/5 --json | json_field clip_id)
"$or_bin" timeline set-clip-visual --project "$project" --clip "$clip_b" \
  --opacity 8500 --contrast 250 --saturation 1100 --blend screen \
  --transition-in cross_dissolve:1/5:ease_in_out --json >/dev/null

# 3D scene: small framed view lower-left with object + camera motion baked in.
clip_3d=$("$or_bin" timeline insert-clip --project "$project" --track "$v2" --media "$scene3d" \
  --at 0/1 --source-start 0/1 --duration 1/1 --json | json_field clip_id)
"$or_bin" timeline set-clip-visual --project "$project" --clip "$clip_3d" \
  --scale 430 --x -190 --y 140 --opacity 9200 --rotation -4 \
  --mask ellipse --mask-width 8200 --mask-height 9200 --mask-feather 1200 \
  --blend overlay --json >/dev/null

# PiP video with resize, crop, opacity/blend and move/scale keyframes.
clip_pip=$("$or_bin" timeline insert-clip --project "$project" --track "$v3" --media "$video_pip" \
  --at 0/1 --source-start 0/1 --duration 1/1 --json | json_field clip_id)
"$or_bin" timeline set-clip-visual --project "$project" --clip "$clip_pip" \
  --scale 320 --x 190 --y -150 --rotation 3 --opacity 7200 \
  --crop-left 500 --crop-top 300 --crop-right 500 --crop-bottom 300 \
  --blend screen --mask rectangle --mask-width 9000 --mask-height 8800 --mask-feather 1000 \
  --json >/dev/null
"$or_bin" timeline add-keyframe --project "$project" --clip "$clip_pip" --channel x --at 0/1 --value 190 --easing linear --json >/dev/null
"$or_bin" timeline add-keyframe --project "$project" --clip "$clip_pip" --channel x --at 1/1 --value 270 --easing ease_in_out --json >/dev/null
"$or_bin" timeline add-keyframe --project "$project" --clip "$clip_pip" --channel y --at 0/1 --value -170 --easing linear --json >/dev/null
"$or_bin" timeline add-keyframe --project "$project" --clip "$clip_pip" --channel y --at 1/1 --value -110 --easing ease_in_out --json >/dev/null
"$or_bin" timeline add-keyframe --project "$project" --clip "$clip_pip" --channel scale_x --at 0/1 --value 300 --easing linear --json >/dev/null
"$or_bin" timeline add-keyframe --project "$project" --clip "$clip_pip" --channel scale_x --at 1/1 --value 360 --easing ease_in_out --json >/dev/null
"$or_bin" timeline add-keyframe --project "$project" --clip "$clip_pip" --channel opacity --at 0/1 --value 6500 --easing linear --json >/dev/null
"$or_bin" timeline add-keyframe --project "$project" --clip "$clip_pip" --channel opacity --at 1/1 --value 9500 --easing ease_out --json >/dev/null

# PNG with alpha: resize/move/rotate keyframes.
clip_png=$("$or_bin" timeline insert-clip --project "$project" --track "$v4" --media "$image_alpha" \
  --at 0/1 --source-start 0/1 --duration 1/1 --json | json_field clip_id)
"$or_bin" timeline set-clip-visual --project "$project" --clip "$clip_png" \
  --scale 280 --x -230 --y -140 --rotation -8 --opacity 7800 \
  --brightness 200 --vignette 1800 --blend overlay --json >/dev/null
"$or_bin" timeline add-keyframe --project "$project" --clip "$clip_png" --channel rotation --at 0/1 --value -8000 --easing linear --json >/dev/null
"$or_bin" timeline add-keyframe --project "$project" --clip "$clip_png" --channel rotation --at 1/1 --value 12000 --easing ease_out --json >/dev/null
"$or_bin" timeline add-keyframe --project "$project" --clip "$clip_png" --channel x --at 0/1 --value -230 --easing linear --json >/dev/null
"$or_bin" timeline add-keyframe --project "$project" --clip "$clip_png" --channel x --at 1/1 --value -170 --easing ease_in_out --json >/dev/null
"$or_bin" timeline add-keyframe --project "$project" --clip "$clip_png" --channel scale_x --at 0/1 --value 260 --easing linear --json >/dev/null
"$or_bin" timeline add-keyframe --project "$project" --clip "$clip_png" --channel scale_x --at 1/1 --value 320 --easing ease_in_out --json >/dev/null

# Multi-track audio: music bed, synthetic voice bursts, SFX whoosh.
clip_music=$("$or_bin" timeline insert-clip --project "$project" --track "$a0" --media "$music" \
  --at 0/1 --source-start 0/1 --duration 1/1 --json | json_field clip_id)
"$or_bin" timeline set-clip-audio --project "$project" --clip "$clip_music" \
  --gain-millidecibels -5000 --pan-basis-points -1500 --fade-in 1/20 --fade-out 1/20 --json >/dev/null
clip_voice=$("$or_bin" timeline insert-clip --project "$project" --track "$a1" --media "$voice" \
  --at 0/1 --source-start 0/1 --duration 1/1 --json | json_field clip_id)
"$or_bin" timeline set-clip-audio --project "$project" --clip "$clip_voice" \
  --gain-millidecibels -3000 --pan-basis-points 1200 --compressor-threshold-db -18 --compressor-ratio 250 --json >/dev/null
clip_sfx=$("$or_bin" timeline insert-clip --project "$project" --track "$a2" --media "$sfx" \
  --at 0/1 --source-start 0/1 --duration 1/1 --json | json_field clip_id)
"$or_bin" timeline set-clip-audio --project "$project" --clip "$clip_sfx" \
  --gain-millidecibels -2000 --pan-basis-points 800 --reverb-decay-ms 400 --reverb-mix 1200 --json >/dev/null

# Title text (animated) plus two dynamic captions changing at 0.5 s.
title=$("$or_bin" timeline insert-text --project "$project" --track "$t0" \
  --at 0/1 --duration 1/1 --text "OR · CI SMOKE · 1s" --json | json_field clip_id)
"$or_bin" timeline set-text --project "$project" --track "$t0" --clip "$title" \
  --size-pt 26 --weight bold --color '#F8FAFC' --background '#0F172A' --background-padding 12 \
  --offset-y -135 --json >/dev/null
"$or_bin" timeline add-keyframe --project "$project" --clip "$title" --channel opacity --at 0/1 --value 5000 --easing ease_out --json >/dev/null
"$or_bin" timeline add-keyframe --project "$project" --clip "$title" --channel opacity --at 1/2 --value 10000 --easing linear --json >/dev/null
"$or_bin" timeline add-keyframe --project "$project" --clip "$title" --channel scale_x --at 0/1 --value 900 --easing ease_out --json >/dev/null
"$or_bin" timeline add-keyframe --project "$project" --clip "$title" --channel scale_x --at 1/1 --value 1040 --easing linear --json >/dev/null

cap1=$("$or_bin" timeline insert-caption --project "$project" --track "$c0" \
  --at 0/1 --duration 1/2 --text "CI smoke 1s — first half (0.0–0.5 s)" --json | json_field clip_id)
"$or_bin" timeline set-text --project "$project" --track "$c0" --clip "$cap1" \
  --size-pt 20 --color '#FDE68A' --background '#111827' --background-opacity 220 \
  --offset-y 118 --json >/dev/null
cap2=$("$or_bin" timeline insert-caption --project "$project" --track "$c0" \
  --at 1/2 --duration 1/2 --text "CI smoke 1s — second half (0.5–1.0 s)" --json | json_field clip_id)
"$or_bin" timeline set-text --project "$project" --track "$c0" --clip "$cap2" \
  --size-pt 20 --color '#93C5FD' --background '#111827' --background-opacity 220 \
  --offset-y 118 --json >/dev/null

# Normalise media sources to portable project-relative paths. `media add`
# records the source path; the fixture keeps every asset under media/ and uses
# project_file sources. The 3D scene is embedded inline by `3d add` and is
# already portable.
python3 - "$project" <<'PY'
import json, sys
from pathlib import Path
path = Path(sys.argv[1])
doc = json.loads(path.read_text(encoding="utf-8"))
project = doc["project"]
canonical = (
    "video_a.mp4", "video_b.mp4", "video_pip.mp4",
    "image_alpha.png", "audio_music.wav", "audio_voice.wav", "audio_sfx.wav",
)
for item in project["media"]:
    source = item.get("source", {})
    if source.get("kind") == "scene3d":
        continue
    name = Path(source.get("uri", "")).name
    for candidate in canonical:
        if name == candidate or name.endswith("_" + candidate):
            item["source"] = {"kind": "project_file", "uri": f"media/{candidate}"}
            break
    else:
        raise SystemExit(f"unmapped media source: {source}")
text = json.dumps(doc, indent=2, ensure_ascii=False) + "\n"
if "/home/" in text or "/tmp/" in text:
    raise SystemExit("fixture project still carries an absolute host path")
path.write_text(text, encoding="utf-8")
PY

"$or_bin" project validate --file "$project" --json | python3 -c '
import json, sys
report = json.load(sys.stdin)["project_validate"]
assert report["ok"], report
assert report["errors"] == [], report["errors"]
assert report["missing_media"] == [], report["missing_media"]
assert report["duration"] == {"numerator": 1, "denominator": 1}, report["duration"]
assert (report["canvas_width"], report["canvas_height"]) == (640, 360), report
print("fixture project validates: 1s, 640x360, 30fps, no missing media")
'

cat > "$project_dir/README.md" <<'EOF'
# Opencut Reinforced — CI smoke fixture (1 second, 100% synthetic)

Reusable fresh-machine fixture for Debian/Ubuntu/Flatpak CI and future
macOS/Windows smoke lanes. All media is generated locally by
`scripts/make_ci_smoke_fixture.sh`; no user project or third-party asset is
included. Every media source is a portable `project_file` path under `media/`.

## Contents (0.0 → 1.0 s, 30 fps, 640×360)

- **Video base** (`V1`): 0.6 s animated test pattern with brightness, contrast,
  saturation, exposure, temperature, curves, blur and a fade-out transition;
  a second 0.6 s video clip overlaps 0.4–1.0 s on `V2` with a cross dissolve and
  screen blend.
- **PiP video** (`V3`): 320×180 clip resized, cropped, screen-blended, moving
  and scaling on x/y/scale_x/opacity keyframes.
- **3D scene** (`V2/V3` area): primitive box + sphere with object animation and
  moving 3D camera keyframes, clipped as an ellipse-masked overlay.
- **PNG with alpha** (`V4`): transparent still with scale/move/rotation
  keyframes and overlay blend.
- **Text + dynamic captions**: animated title text on a text track, plus two
  caption clips changing content at 0.5 s (`0.0–0.5` and `0.5–1.0`).
- **3 audio tracks**: synthetic chord music bed, syllable-like voice bursts and
  a whoosh SFX, with gain/pan/fade/compressor/reverb settings so the mix is
  clearly non-silent.

## Rebuild

```sh
scripts/make_ci_smoke_fixture.sh --out fixtures/ci-smoke-1s
```

## Validate / export

```sh
/opt/opencut-reinforced/or project validate --file fixtures/ci-smoke-1s/ci-smoke-1s.orproj --json
OR_DISABLE_HW_ENCODE=1 /opt/opencut-reinforced/or export start --help
```

The CI lane exports this project to MP4 (H.264 8-bit software), WAV and a PNG
sequence, checks 30 frames / 1.0 s / BT.709 TV range and verifies the audio mix
RMS is above silence.
EOF

rm -rf "$out"
mkdir -p "$out"
cp -a "$project_dir/." "$out/"
echo "built fixture at $out ($(du -sh "$out" | cut -f1))"
find "$out" -maxdepth 2 -type f -printf '%P %s bytes\n' | sort
