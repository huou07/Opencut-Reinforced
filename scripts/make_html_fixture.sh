#!/usr/bin/env bash
# Produces the HTML fixture the companion journey imports, and proves the adapter ran.
#
# The fixture is a real render, not a stored sample: `scripts/html-render/or-title.html`
# is loaded by Chromium through puppeteer, captured as PNG frames and encoded by FFmpeg;
# the record beside the result is written by `or tools provenance write` with the command
# that ran, so running this on another host re-records that host's Node, Chrome and FFmpeg.
#
# The last thing it does is the part that makes it a PROOF rather than a transcript: it
# checks that frames 0 and 89 differ. A capture that ignored `window.frame` would write
# ninety identical images and report success, and no file-size check would notice.
#
# Usage: bash scripts/make_html_fixture.sh [path/to/or]
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
or="${1:-$root/target/release/or}"
renderer="$root/scripts/html-render"
page="$renderer/or-title.html"
out="$root/scripts/ui_scenarios/companion-html-title.webm"
# Frames land under `target/`, not a temporary folder, because the command is recorded
# in the provenance sidecar: a path that survives the run is one a person can follow,
# and `/tmp/tmp.LlYIBJs427` in an evidence record is a path nobody can check.
frames="$root/target/html-fixture-frames"
rm -rf "$frames"

[ -x "$or" ] || { echo "missing or binary: $or" >&2; exit 2; }
command -v node >/dev/null || { echo "missing node" >&2; exit 2; }

if [ ! -d "$renderer/node_modules/puppeteer" ]; then
  echo "installing the HTML renderer in $renderer"
  (cd "$renderer" && npm install --no-audit --no-fund >/dev/null)
fi

version="$(node -p "require('$renderer/node_modules/puppeteer/package.json').version")"
arguments=("$page" "$frames" 90 1280 720)
OR_COMPANION_DIR="$renderer" node "$renderer/render.js" "${arguments[@]}"

# The claim the journey rests on: the page ANIMATES, so the FIRST and LAST frames differ.
#
# The last frame is found rather than spelled `frame-0089.png`: the capture count is an
# argument above, and a hard-coded name would silently compare frame 0 with itself the
# day somebody captures a shorter run — a check that passes by asking the wrong question.
first="$(ls "$frames" | head -n 1)"
last="$(ls "$frames" | tail -n 1)"
if [ "$first" = "$last" ] || cmp -s "$frames/$first" "$frames/$last"; then
  echo "FAIL: $first and $last are identical, so the adapter never reached window.frame" >&2
  exit 1
fi

ffmpeg -y -hide_banner -loglevel error -framerate 30 -i "$frames/frame-%04d.png" \
  -c:v libvpx-vp9 -crf 32 -b:v 0 -row-mt 1 -pix_fmt yuv420p "$out"

record=(tools provenance write --tool html --output "$out"
        --manifest "$page" --version "$version"
        -- node "scripts/html-render/render.js" "${arguments[@]}")
"$or" "${record[@]}" >/dev/null

ls -l "$out" "$out.orprovenance.json"
