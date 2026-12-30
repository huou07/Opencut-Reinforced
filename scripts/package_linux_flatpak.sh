#!/usr/bin/env bash
set -euo pipefail

if [[ "$#" -ne 3 ]]; then
  echo "usage: package_linux_flatpak.sh <linux-bundle> <output.flatpak> <40-character-source-sha>" >&2
  exit 2
fi

bundle="$1"
output="$2"
source_sha="$3"
app_id="io.github.huou07.or_app"
script_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
repo_root="$(cd -- "$script_dir/.." && pwd)"
packaging="$repo_root/flatpak"

[[ "$source_sha" =~ ^[0-9a-f]{40}$ ]] || { echo "source SHA must be 40 lowercase hexadecimal characters" >&2; exit 2; }

missing=()
require_file() {
  local path="$1" kind="$2"
  if [[ ! -e "$path" ]]; then
    missing+=("missing: $path")
  elif [[ "$kind" == "executable" && ! -x "$path" ]]; then
    missing+=("not executable: $path")
  elif [[ "$kind" == "non-empty" && ! -s "$path" ]]; then
    missing+=("empty: $path")
  fi
}
require_tool() {
  command -v "$1" >/dev/null 2>&1 || missing+=("missing tool on PATH: $1")
}

[[ -d "$bundle" ]] || {
  echo "packaging failed: the Flutter Linux bundle does not exist: $bundle" >&2
  echo "  build it first: (cd apps/or_app && flutter build linux --release)" >&2
  exit 1
}

require_file "$bundle/or_app" executable
require_file "$bundle/ffmpeg" executable
require_file "$bundle/ffprobe" executable
# The Flatpak is a first-class release next to the .deb: it must carry the same
# payload, not a subset. The 2026-12-29 audit found the 0.1.29 Flatpak installed
# without the bundled Whisper engine (no whisper-cli / or-whisper-provider) and
# a hand-built bundle could also arrive without the staged web editor or the
# `or` CLI, so every feature that works in the .deb release must be required here
# too. The release lane stages these once and packages both from the same tree.
require_file "$bundle/or" executable
require_file "$bundle/whisper-cli" executable
require_file "$bundle/or-whisper-provider" executable
require_file "$bundle/data/web/index.html" non-empty
require_file "$bundle/data/web/main.dart.js" non-empty
require_file "$packaging/io.github.huou07.or_app.yml" non-empty
require_file "$packaging/io.github.huou07.or_app.metainfo.xml" non-empty
require_file "$packaging/io.github.huou07.or_app.desktop" non-empty
require_file "$packaging/icon.png" non-empty
require_tool flatpak
require_tool flatpak-builder
require_tool appstreamcli
require_tool readelf

if ! bash "$script_dir/stage_codec_licences.sh" verify "$bundle"; then
  missing+=("the packaged licence tree is incomplete (listed above)")
fi

if (( ${#missing[@]} )); then
  echo "packaging failed: $(( ${#missing[@]} )) precondition(s) not met for $bundle" >&2
  printf '  %s\n' "${missing[@]}" >&2
  cat >&2 <<'HINT'

  The Flatpak shares the .deb release payload. Build the bundle with the staged
  runtime (scripts/stage_desktop_runtime.py --require whisper,provider,or --download-whisper),
  the web editor (scripts/stage_web_bundle.sh bundle apps/or_app/build/web) and the
  licence tree (scripts/stage_codec_licences.sh stage ...), then package the .deb
  and the .flatpak from that one bundle.
HINT
  exit 1
fi

appstreamcli validate --no-net "$packaging/io.github.huou07.or_app.metainfo.xml"
desktop-file-validate "$packaging/io.github.huou07.or_app.desktop"

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
src="$work/src"
mkdir -p "$src/bundle"
cp -a "$bundle/." "$src/bundle/"
python3 "$repo_root/scripts/sanitize_bundle_paths.py" "$src/bundle" "$HOME"
# No Android JNI asset and no ELF that needs a host JDK belongs in a Linux
# desktop payload: the transitive `jni` package's libdartjni.so is declared as
# an FFI plugin on Linux and links libjvm.so, which a clean machine does not
# have (2026-12-30 audit). The build filters it and this is the packaging-level
# guard that fails loudly if the payload somehow still carries it.
rm -f "$src/bundle/lib/libdartjni.so" "$src/bundle/lib/libdartjni.so.*"
if [[ -e "$src/bundle/lib/libdartjni.so" ]]; then
  echo "packaging failed: libdartjni.so could not be removed from the bundle" >&2
  exit 1
fi
while IFS= read -r -d '' binary; do
  readelf -h "$binary" >/dev/null 2>&1 || continue
  if readelf -d "$binary" 2>/dev/null | grep -q 'libjvm\.so'; then
    echo "packaging failed: $binary needs libjvm.so (a host JDK), which a clean machine does not have" >&2
    exit 1
  fi
done < <(find "$src/bundle" -type f -print0)
# Normalise owner-only build-tree directory modes so the sandboxed app can read
# its own payload when installed for a normal user.
chmod -R u+rwX,go+rX "$src/bundle"
rm -f "$src/bundle/ffmpeg-link-probe"
install -m 755 "$packaging/launcher.sh" "$src/launcher.sh"
install -m 644 "$packaging/io.github.huou07.or_app.desktop" "$src/io.github.huou07.or_app.desktop"
install -m 644 "$packaging/io.github.huou07.or_app.metainfo.xml" "$src/io.github.huou07.or_app.metainfo.xml"
install -m 644 "$packaging/icon.png" "$src/icon.png"

# The manifest is staged beside its source tree so flatpak-builder never walks
# the repository (target/, build/ and dist/ are not Flatpak inputs).
sed 's/^app-id:.*/app-id: '"$app_id"'/' "$packaging/io.github.huou07.or_app.yml" \
  | sed 's|path: \.|path: src|' > "$work/manifest.yml"

flatpak-builder --user --force-clean \
  --repo="$work/repo" --state-dir="$work/state" "$work/build" "$work/manifest.yml"

mkdir -p "$(dirname -- "$output")"
flatpak build-bundle "$work/repo" "$output" "$app_id" \
  --runtime-repo=https://flathub.org/repo/flathub.flatpakrepo
flatpak build-import-bundle --help >/dev/null 2>&1 || true

echo "built $output"
flatpak info --show-metadata "$output" 2>/dev/null | head -20 || true
sha256sum "$output"
