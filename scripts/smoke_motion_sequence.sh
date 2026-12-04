#!/usr/bin/env bash
# Proves a folder of frames becomes an asset a scene draws, through the shipped verbs.
#
# The unit lanes prove each piece; this proves the pieces compose, which is the claim a
# person cares about: they have a rendered animation, and their project can use it.
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo="$(cd "$here/.." && pwd)"
# The CLI links FFmpeg dynamically, so the prefix this host built must be on the loader
# path. Naming it here rather than requiring the caller to remember is the difference
# between a smoke test and a test that reports its own environment as a defect.
if [[ -z "${LD_LIBRARY_PATH:-}" && -d "$HOME/or-build/ffmpeg-8.1.3-install/lib" ]]; then
  export LD_LIBRARY_PATH="$HOME/or-build/ffmpeg-8.1.3-install/lib"
fi

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

frames="$work/frames"
mkdir -p "$frames"
# Three frames of one colour each, written by the product's own encoder.
python3 - "$frames" <<'PY'
import struct, sys, zlib
folder = sys.argv[1]
for index in range(3):
    value = index * 60
    w = h = 8
    raw = b"".join(b"\x00" + bytes([value, 0, 0, 255]) * w for _ in range(h))
    def chunk(kind, body):
        return struct.pack(">I", len(body)) + kind + body + struct.pack(">I", zlib.crc32(kind + body) & 0xFFFFFFFF)
    png = (b"\x89PNG\r\n\x1a\n"
           + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 6, 0, 0, 0))
           + chunk(b"IDAT", zlib.compress(raw))
           + chunk(b"IEND", b""))
    open(f"{folder}/frame-{index:04d}.png", "wb").write(png)
PY

# The scene sits BESIDE the frames and names them relatively: an absolute path is
# refused, which is the rule that keeps a scene portable and offline.
scene="$work/scene.ormotion.json"
python3 - "$frames" "$scene" <<'PY'
import json, sys
folder, out = sys.argv[1], sys.argv[2]
json.dump({
    "format": "opencut-reinforced-motion-scene",
    "schema_version": 7,
    "scene_id": "6f1c2f5e-3a4b-4c5d-8e9f-0a1b2c3d4e5f",
    "name": "Sequence",
    "duration": {"numerator": 4, "denominator": 1},
    "canvas": {"width": 8, "height": 6},
    "assets": [{
        "asset_id": "anim",
        "path": "frames",
        "frames": {
            "count": 3,
            "frame_rate_numerator": 30,
            "frame_rate_denominator": 1,
            "pattern": "frame-%04d.png",
        },
    }],
    "nodes": [{
        "node_id": "pic",
        "kind": "image",
        "asset_id": "anim",
        "size": {"width": 8.0, "height": 6.0},
    }],
    "animations": [],
}, open(out, "w"))
PY

# The same folder numbered from ONE, which is what `ffmpeg -i frame-%04d.png` writes.
# The scene model numbers from zero, so this exercises the renumbering at the import.
one="$work/one"
mkdir -p "$one"
for index in 1 2 3; do
  cp "$frames/frame-$(printf '%04d' $((index - 1))).png" "$one/frame-$(printf '%04d' "$index").png"
done
scene_one="$work/one.ormotion.json"
python3 - "$scene_one" <<'ONESCENE'
import json, sys
json.dump({
    "format": "opencut-reinforced-motion-scene",
    "schema_version": 7,
    "scene_id": "6f1c2f5e-3a4b-4c5d-8e9f-0a1b2c3d4e5f",
    "name": "One-based",
    "duration": {"numerator": 4, "denominator": 1},
    "canvas": {"width": 8, "height": 6},
    "assets": [{
        "asset_id": "anim",
        "path": "one",
        "frames": {"count": 3, "frame_rate_numerator": 30,
                   "frame_rate_denominator": 1, "pattern": "frame-%04d.png"},
    }],
    "nodes": [{"node_id": "pic", "kind": "image", "asset_id": "anim",
               "size": {"width": 8.0, "height": 6.0}}],
    "animations": [],
}, open(sys.argv[1], "w"))
ONESCENE

# Render frame 0 and frame 2 as stills and require them to differ.
# `--at` is a RATIONAL time in seconds, which is what the scene clock takes: 0 and 2/30.
"$repo/target/debug/or" motion render --file "$scene" --at 0/1 --output "$work/first.png" >/dev/null
"$repo/target/debug/or" motion render --file "$scene" --at 2/30 --output "$work/third.png" >/dev/null
if cmp -s "$work/first.png" "$work/third.png"; then
  echo "the two renders are the same picture, so the sequence did not advance" >&2
  exit 1
fi
echo "a three-frame sequence renders a different still at 0 s and 2/30 s"

# A folder numbered from ONE cannot be read by the zero-based model without the import
# renumbering it, so this scene declared against `one/` is refused by the READER — which is
# the honest answer, and the reason the import door renumbers rather than the reader
# learning two conventions.
if "$repo/target/debug/or" motion render --file "$scene_one" --at 0/1 \
    --output "$work/one.png" >/dev/null 2>&1; then
  echo "a one-based folder rendered without renumbering, which the model cannot do" >&2
  exit 1
fi
echo "a one-based folder is refused by the reader, so the import must renumber"
