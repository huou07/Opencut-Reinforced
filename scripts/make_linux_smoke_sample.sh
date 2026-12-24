#!/usr/bin/env bash
# Builds the portable 1-second Linux smoke-test project shipped as a release asset.
#
# Usage: bash scripts/make_linux_smoke_sample.sh [--out PATH.tar.gz] [--or PATH]
#
# The generated project is self-contained: every media item is a project-relative
# `project_file` under `media/`, so moving or extracting the archive on another
# machine keeps the timeline and preview intact. Media is synthesised locally
# with the host FFmpeg (tiny H.264/AAC video, PNG still and PCM tone); nothing is
# downloaded and no third-party media is used.
set -euo pipefail

out="$(pwd)/opencut-reinforced-sample-1s.tar.gz"
or_bin="${OR_BIN:-}"
script_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
repo_root="$(cd -- "$script_dir/.." && pwd)"

while (( $# )); do
  case "$1" in
    --out)
      out="${2:?--out needs a path}"
      shift 2
      ;;
    --or)
      or_bin="${2:?--or needs a path}"
      shift 2
      ;;
    -h|--help)
      sed -n '2,10p' "${BASH_SOURCE[0]}"
      exit 0
      ;;
    *)
      echo "usage: $0 [--out PATH.tar.gz] [--or PATH]" >&2
      exit 2
      ;;
  esac
done

if [[ -z "$or_bin" ]]; then
  if [[ -x "$repo_root/apps/or_app/build/linux/x64/release/bundle/or" ]]; then
    or_bin="$repo_root/apps/or_app/build/linux/x64/release/bundle/or"
  else
    or_bin="$(command -v or || true)"
  fi
fi
[[ -x "$or_bin" ]] || { echo "missing or binary; pass --or PATH or put or on PATH" >&2; exit 1; }
command -v ffmpeg >/dev/null || { echo "missing ffmpeg on PATH" >&2; exit 1; }

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
project_dir="$work/opencut-reinforced-sample-1s"
mkdir -p "$project_dir/media"

ffmpeg -hide_banner -loglevel error -y \
  -f lavfi -i "color=c=0x1E5AA8:s=640x360:d=1:r=30" \
  -f lavfi -i "sine=frequency=440:sample_rate=48000:duration=1" \
  -t 1 -c:v libx264 -preset ultrafast -crf 28 -pix_fmt yuv420p \
  -c:a aac -b:a 64k "$project_dir/media/video.mp4"
ffmpeg -hide_banner -loglevel error -y \
  -f lavfi -i "color=c=0xF2A900:s=160x90" -frames:v 1 "$project_dir/media/image.png"
ffmpeg -hide_banner -loglevel error -y \
  -f lavfi -i "sine=frequency=660:sample_rate=48000:duration=1" \
  -ac 1 -c:a pcm_s16le "$project_dir/media/tone.wav"

project="$project_dir/sample-1s.orproj"
"$or_bin" project create --file "$project" --name "OR 1-second Linux Smoke Sample" --json >/dev/null
"$or_bin" timeline set-frame-rate --project "$project" --rate 30/1 --json >/dev/null
"$or_bin" timeline set-canvas --project "$project" --width 640 --height 360 --json >/dev/null
"$or_bin" media add --project "$project" --source "$project_dir/media/video.mp4" --json >/dev/null
"$or_bin" media add --project "$project" --source "$project_dir/media/image.png" --json >/dev/null
"$or_bin" media add --project "$project" --source "$project_dir/media/tone.wav" --json >/dev/null
# media add copies audio into the project's media folder; the remaining files
# are already there. Normalise all three sources to project-relative paths below.

json_field() {
  python3 -c 'import json,sys; print(json.load(sys.stdin)[sys.argv[1]])' "$1"
}
media_id_for() {
  "$or_bin" media list --project "$project" --json |
    python3 -c 'import json,sys
suffix=sys.argv[1]
print(next(m["id"] for m in json.load(sys.stdin)["media_page"]["items"]
           if m["source"].get("uri","").endswith(suffix)))' "$1"
}
track_id() {
  "$or_bin" timeline tracks --project "$project" --json |
    python3 -c 'import json,sys
kind=sys.argv[1]; index=int(sys.argv[2])
ids=[t["track_id"] for t in json.load(sys.stdin)["timeline_tracks_v2"] if t["kind"]==kind]
print(ids[index])' "$1" "$2"
}

video_id="$(media_id_for video.mp4)"
image_id="$(media_id_for image.png)"
audio_id="$(media_id_for tone.wav)"

"$or_bin" timeline add-track --project "$project" --kind video --json >/dev/null
"$or_bin" timeline add-track --project "$project" --kind video --json >/dev/null
"$or_bin" timeline add-track --project "$project" --kind audio --json >/dev/null
"$or_bin" timeline add-track --project "$project" --kind caption --json >/dev/null
v0="$(track_id video 0)"
v1="$(track_id video 1)"
a0="$(track_id audio 0)"
c0="$(track_id caption 0)"

"$or_bin" timeline insert-clip --project "$project" --track "$v0" --media "$video_id" \
  --at 0/1 --source-start 0/1 --duration 1/1 --json >/dev/null
image_clip="$("$or_bin" timeline insert-clip --project "$project" --track "$v1" --media "$image_id" \
  --at 0/1 --source-start 0/1 --duration 1/1 --json | json_field clip_id)"
"$or_bin" timeline set-clip-visual --project "$project" --clip "$image_clip" \
  --scale 400 --x 220 --y -190 --json >/dev/null
"$or_bin" timeline insert-clip --project "$project" --track "$a0" --media "$audio_id" \
  --at 0/1 --source-start 0/1 --duration 1/1 --json >/dev/null
caption_clip="$("$or_bin" timeline insert-caption --project "$project" --track "$c0" \
  --at 0/1 --duration 1/1 --text "1-second sample: Video + Image + Audio + Caption" \
  --json | json_field clip_id)"
"$or_bin" timeline set-text --project "$project" --track "$c0" --clip "$caption_clip" \
  --size-pt 28 --color '#FFFFFF' --background '#101820' --offset-y 120 --json >/dev/null

# Remove the audio copy created by media add and rewrite every media source to
# the portable project_file form.
rm -f "$project_dir"/media/*_tone.wav
python3 - "$project" <<'PY'
import json, sys
path = sys.argv[1]
with open(path, encoding="utf-8") as handle:
    document = json.load(handle)
for item in document["project"]["media"]:
    uri = item["source"].get("uri", "")
    if uri.endswith("video.mp4"):
        item["source"] = {"kind": "project_file", "uri": "media/video.mp4"}
    elif uri.endswith("image.png"):
        item["source"] = {"kind": "project_file", "uri": "media/image.png"}
    elif "tone.wav" in uri:
        item["source"] = {"kind": "project_file", "uri": "media/tone.wav"}
with open(path, "w", encoding="utf-8") as handle:
    json.dump(document, handle, indent=2)
    handle.write("\n")
PY

"$or_bin" project validate --file "$project" --json |
  python3 -c 'import json,sys; report=json.load(sys.stdin)["project_validate"]; assert report["ok"], report; assert report["missing_media"] == [], report; print("sample project validates:", report["duration"], report["canvas_width"], "x", report["canvas_height"])'

cat > "$project_dir/README.md" <<'EOF'
# Opencut Reinforced — 1-second Linux smoke-test project

A self-contained, 1-second project with all four core timeline/preview components:

- one 1-second H.264/AAC video clip (blue frame, 440 Hz tone)
- one PNG image layer above the video
- one 1-second PCM audio clip (660 Hz tone)
- one caption clip displaying text in the preview

All media lives under `media/` and every media item uses a project-relative
`project_file` source, so the folder can be moved or extracted anywhere.

## Open

In the app, choose **Open Project** and select `sample-1s.orproj`.
From a packaged install you can also launch directly:

```sh
OR_OPEN_PROJECT="$PWD/sample-1s.orproj" /opt/opencut-reinforced/or_app
# or, for the Flatpak:
OR_OPEN_PROJECT="$PWD/sample-1s.orproj" flatpak run io.github.huou07.or_app
```

Inspect it from the CLI:

```sh
/opt/opencut-reinforced/or project validate --file sample-1s.orproj --json
/opt/opencut-reinforced/or timeline overview --project sample-1s.orproj --json
```
EOF
cp "$script_dir/make_linux_smoke_sample.sh" "$project_dir/make_sample.sh"
chmod 755 "$project_dir/make_sample.sh"

mkdir -p "$(dirname -- "$out")"
tar -C "$work" -czf "$out" "opencut-reinforced-sample-1s"
echo "built $out ($(wc -c < "$out") bytes)"
sha256sum "$out"
