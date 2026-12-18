#!/usr/bin/env bash
# Stages the Flutter web build beside a desktop bundle, so the embedded surface
# serves the SAME editor the window runs instead of a second page.
#
# Placement is what `web_bundle_root` in `crates/or_app_bridge/src/api/web_surface.rs`
# looks for: `data/web` beside the executable on Linux and Windows. A directory
# without `index.html` is refused here rather than staged, because the server would
# fall back to its embedded page and the mistake would look like "the web UI is
# still the old one".
set -euo pipefail

if [[ "$#" -ne 2 ]]; then
  echo "usage: stage_web_bundle.sh <desktop-bundle> <flutter-web-build>" >&2
  exit 2
fi

bundle="$1"
web="$2"

for path in "$web/index.html" "$web/main.dart.js" "$bundle"; do
  [[ -e "$path" ]] || { echo "missing: $path" >&2; exit 1; }
done

destination="$bundle/data/web"
rm -rf "$destination"
mkdir -p "$destination"
cp -a "$web/." "$destination/"
chmod -R u+rwX,go+rX "$destination"

[[ -f "$destination/index.html" ]] || { echo "index.html did not arrive" >&2; exit 1; }
[[ -f "$destination/main.dart.js" ]] || { echo "main.dart.js did not arrive" >&2; exit 1; }
if [[ ! -d "$destination/canvaskit" ]]; then
  echo "warning: the build has no canvaskit; Flutter falls back to its CDN" >&2
fi
du -sh "$destination"
echo "staged the browser build beside $bundle"
