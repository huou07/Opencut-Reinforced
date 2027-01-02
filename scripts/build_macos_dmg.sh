#!/usr/bin/env bash
# Build the distributable Apple Silicon macOS disk image.
#
# Usage: scripts/build_macos_dmg.sh
# Env: OR_FFMPEG_PREFIX overrides the bundled FFmpeg install prefix.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
APP_NAME="Opencut Reinforced"
BUNDLE_ID="io.github.huou07.orApp"
APP_BUILD="$ROOT/apps/or_app/build/macos/Build/Products/Release/or_app.app"
FFMPEG_PREFIX="${OR_FFMPEG_PREFIX:-$HOME/Library/Caches/OpencutReinforced/ffmpeg-8.1.3-macos-image-support/ffmpeg-install}"
VERSION="$(sed -nE 's/^version:[[:space:]]*([^+[:space:]]+).*/\1/p' "$ROOT/apps/or_app/pubspec.yaml" | head -1)"
[[ -n "$VERSION" ]] || VERSION="0.0.0"
ARCH="$(uname -m)"
[[ "$ARCH" == "arm64" ]] || { echo "error: the distributable image must be built on Apple Silicon" >&2; exit 1; }
[[ -f "$FFMPEG_PREFIX/lib/pkgconfig/libavutil.pc" ]] || {
  echo "error: no pinned FFmpeg prefix at $FFMPEG_PREFIX" >&2
  echo "       run scripts/stage_macos_ffmpeg.sh first (Homebrew's GPL FFmpeg is rejected)" >&2
  exit 1
}

# The distributable app must carry the local transcription runtime; otherwise the
# Speech model picker advertises models it can never install or run. Prefer an
# explicit path, then the helpers a debug bundle already carries, then PATH, and
# build the provider adapter from this checkout when it is not supplied.
whisper_cli="${OR_WHISPER_CLI_PATH:-}"
if [[ -z "$whisper_cli" ]]; then
  for candidate in \
    "$ROOT/apps/or_app/build/macos/Build/Products/Debug/or_app.app/Contents/MacOS/whisper-cli" \
    "$ROOT/apps/or_app/build/macos/Build/Products/Release/or_app.app/Contents/MacOS/whisper-cli"; do
    if [[ -x "$candidate" ]]; then whisper_cli="$candidate"; break; fi
  done
fi
if [[ -z "$whisper_cli" ]]; then
  whisper_cli="$(command -v whisper-cli || true)"
fi
[[ -n "$whisper_cli" && -x "$whisper_cli" ]] || {
  echo "error: whisper-cli was not found. Set OR_WHISPER_CLI_PATH or build whisper.cpp v1.9.4." >&2
  exit 1
}

whisper_provider="${OR_WHISPER_PROVIDER_PATH:-$ROOT/target/release/or-whisper-provider}"
if [[ ! -x "$whisper_provider" ]]; then
  (cd "$ROOT" && cargo build --locked --release -p or_whisper_provider)
fi
[[ -x "$whisper_provider" ]] || {
  echo "error: the whisper provider adapter could not be built." >&2
  exit 1
}

# Never ship a CPU-only whisper-cli: the bundled captions must use Metal on an
# Apple Silicon Mac. A CPU build reports no METAL backend in `--version`/system info.
whisper_libs="$(otool -L "$whisper_cli")"
if [[ "$whisper_libs" != *MetalKit.framework* ]] \
   || ! grep -c 'ggml_metal_kargs_' <<< "$(strings "$whisper_cli")" >/dev/null; then
  echo "error: $whisper_cli has no embedded Metal backend; rebuild it with scripts/build_macos_whisper_cli.sh (GGML_METAL=ON, GGML_METAL_EMBED_LIBRARY=ON)" >&2
  exit 1
fi

export OR_WHISPER_CLI_PATH="$whisper_cli"
export OR_WHISPER_PROVIDER_PATH="$whisper_provider"
export OR_WHISPER_LICENSE_PATH="${OR_WHISPER_LICENSE_PATH:-}"
export OR_REQUIRE_TRANSCRIPTION=1

"$ROOT/scripts/build_macos_release.sh"
app_archs="$(lipo -archs "$APP_BUILD/Contents/MacOS/or_app")"
[[ "$app_archs" == "arm64" ]] || {
  echo "error: the distributable app must be arm64 only (found: $app_archs)" >&2
  exit 1
}
(cd "$ROOT" && cargo build --release -p or_cli)

# The Web Remote serves the same Flutter editor beside the app binary
# (`web_bundle_root` looks in Contents/MacOS/data/web and ../Resources/web). A
# DMG built without it answers 404 at the root for every remote browser.
WEB_BUILD="${OR_WEB_BUILD:-$ROOT/apps/or_app/build/web}"
if [[ ! -f "$WEB_BUILD/index.html" ]]; then
  (cd "$ROOT/apps/or_app" && flutter --no-version-check build web --release --no-pub --no-web-resources-cdn)
fi
[[ -f "$WEB_BUILD/index.html" && -f "$WEB_BUILD/main.dart.js" ]] || {
  echo "error: no Flutter web build at $WEB_BUILD (set OR_WEB_BUILD or run flutter build web --release)" >&2
  exit 1
}

STAGE="$ROOT/dist/dmg-stage"
rm -rf "$STAGE"
mkdir -p "$STAGE"
ditto "$APP_BUILD" "$STAGE/$APP_NAME.app"
/usr/libexec/PlistBuddy -c "Set :CFBundleIdentifier $BUNDLE_ID" "$STAGE/$APP_NAME.app/Contents/Info.plist"
# Fixed bundle id: the single macOS data root, TCC bookmarks and the updater's
# install path all key on it.
actual_bundle_id="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$STAGE/$APP_NAME.app/Contents/Info.plist")"
[[ "$actual_bundle_id" == "$BUNDLE_ID" ]] || {
  echo "error: bundle identifier changed to $actual_bundle_id (expected $BUNDLE_ID)" >&2
  exit 1
}
# Web assets are not code: they go under Contents/Resources/web (which
# `web_bundle_root` checks via `exe_dir/../Resources/web`). Putting them in
# Contents/MacOS makes codesign treat index.html as an unsigned subcomponent
# and fail the app seal.
WEB_DEST="$STAGE/$APP_NAME.app/Contents/Resources/web"
rm -rf "$WEB_DEST"
mkdir -p "$WEB_DEST"
cp -a "$WEB_BUILD/." "$WEB_DEST/"
chmod -R u+rwX,go+rX "$WEB_DEST"
[[ -f "$WEB_DEST/index.html" && -f "$WEB_DEST/main.dart.js" ]] || {
  echo "error: the web bundle did not stage into $WEB_DEST" >&2
  exit 1
}
echo "staged the web editor at $WEB_DEST"
if [[ ! -d "$WEB_DEST/canvaskit" ]]; then
  echo "warning: the web build has no canvaskit; Flutter falls back to its CDN" >&2
fi

bash "$ROOT/scripts/package_local_macos_app.sh" "$STAGE/$APP_NAME.app" "$FFMPEG_PREFIX"
python3 "$ROOT/scripts/check_app_bundle.py" --platform macos "$STAGE/$APP_NAME.app"

ln -s /Applications "$STAGE/Applications"
cat > "$STAGE/Read me first.txt" <<'TEXT'
Opencut Reinforced — macOS (Apple Silicon, macOS 13 or later)

1. Drag "Opencut Reinforced" into the Applications folder.
2. Open Applications, right-click "Opencut Reinforced", choose Open, then Open
   again. macOS asks this once because the app is signed locally (ad-hoc), not
   notarized. If macOS keeps saying it cannot be opened, go to System Settings
   -> Privacy & Security and press "Open Anyway".
3. After an update from Settings -> Resources & updates the same rule applies:
   the new copy is ad-hoc signed again, so macOS may ask once more to open it.
   Because an ad-hoc signature changes on every build, macOS may also ask again
   for Microphone access or access to a chosen folder (Desktop, Documents,
   Downloads). Allow them again if needed; exports default to Movies, which
   needs no grant.
4. The app creates its own project library and installs the assistant workspace
   and the `or` command on first launch. No terminal is needed.
5. Local captions: open a project, choose Audio, then Speech model, and press
   Download once. The model stays on this Mac. The bundled speech engine uses
   the Metal GPU.
6. Optional: Generate voiceover can download a local speech server with one
   click. In Assistant settings, pick DSH, Claude Code, Codex, OpenCode or your
   own ACP harness.
7. Settings -> Resources & updates shows the bundled runtime, model and harness
   status, and checks public GitHub releases.
8. The app keeps all its data in one folder:
   ~/Library/Application Support/io.github.huou07.orApp (an older
   "Opencut Reinforced" folder is copied into it once on first launch, and kept).

Do not move the app out of Applications after using it; the assistant and the
local server are started from the app bundle.
TEXT

DMG="$ROOT/dist/Opencut-Reinforced-${VERSION}-arm64.dmg"
rm -f "$DMG"
hdiutil create -volname "$APP_NAME" -srcfolder "$STAGE" -ov -format UDZO "$DMG"
hdiutil verify "$DMG"
(cd "$ROOT/dist" && shasum -a 256 "$(basename "$DMG")" > SHA256SUMS.txt && cat SHA256SUMS.txt)
echo "$DMG"
