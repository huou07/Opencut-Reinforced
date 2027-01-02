#!/usr/bin/env bash
set -euo pipefail

# shortcut: this local bundle omits third-party notices; use release packaging before distribution.
script_dir="$(cd -- "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo_root="$(dirname "$script_dir")"

fail() {
  echo "$*" >&2
  exit 1
}

if [[ "$(uname -s)" != Darwin ]]; then
  fail "This helper packages macOS application bundles only."
fi
if [[ $# -ne 2 || "$1" != *.app ]]; then
  fail "usage: $0 <local-app.app> <ffmpeg-install-prefix>"
fi

app="$(cd "$1" && pwd -P)" || fail "No such app bundle: $1"
ffmpeg_prefix="$(cd "$2" && pwd -P)" || fail "No such FFmpeg prefix: $2"
ffmpeg_lib_dir="$ffmpeg_prefix/lib"
ffmpeg_bin_dir="$ffmpeg_prefix/bin"
frameworks="$app/Contents/Frameworks"
helpers="$app/Contents/MacOS"
bridge="$frameworks/or_app_bridge.framework/Versions/A/or_app_bridge"
runtime_dir="$(dirname "$bridge")"

[[ -f "$app/Contents/Info.plist" ]] || fail "Not a macOS app bundle: $app"
[[ -f "$bridge" ]] || fail "Rust bridge framework not found: $bridge"
[[ -d "$ffmpeg_lib_dir" && -d "$ffmpeg_bin_dir" ]] || fail "FFmpeg prefix is incomplete: $ffmpeg_prefix"
for tool in otool install_name_tool codesign python3; do
  command -v "$tool" >/dev/null || fail "Required macOS tool is missing: $tool"
done
for helper in ffmpeg ffprobe; do
  [[ -x "$ffmpeg_bin_dir/$helper" ]] || fail "FFmpeg helper is missing: $ffmpeg_bin_dir/$helper"
done

mkdir -p "$frameworks" "$runtime_dir" "$helpers"
# Start from a clean FFmpeg surface. A previous package may have left another
# ABI (or a GPL build's codec libraries) in these folders, and loading is by
# install name: a stale libavcodec beside a newly linked one is a runtime error
# waiting for the next rebuild.
for directory in "$runtime_dir" "$frameworks"; do
  rm -f "$directory"/libavcodec*.dylib "$directory"/libavformat*.dylib \
    "$directory"/libavutil*.dylib "$directory"/libswresample*.dylib \
    "$directory"/libswscale*.dylib "$directory"/libavfilter*.dylib \
    "$directory"/libavdevice*.dylib "$directory"/libx264*.dylib \
    "$directory"/libx265*.dylib "$directory"/libSvtAv1Enc*.dylib \
    "$directory"/libvpx*.dylib "$directory"/libopus*.dylib \
    "$directory"/libdav1d*.dylib "$directory"/libmp3lame*.dylib \
    "$directory"/libvmaf*.dylib "$directory"/libmpg123*.dylib \
    "$directory"/libssl*.dylib "$directory"/libcrypto*.dylib \
    "$directory"/liblzma*.dylib
done
# libavdevice is optional: the minimal LGPL build the app links does not carry
# it, while a Homebrew FFmpeg's `ffmpeg` CLI does. Packaging either build must
# work, so the pattern is copied when present and skipped when absent.
for pattern in libavcodec*.dylib libavformat*.dylib libavutil*.dylib \
  libswresample*.dylib libswscale*.dylib libavfilter*.dylib \
  libavdevice*.dylib; do
  found=0
  for source in "$ffmpeg_lib_dir"/$pattern; do
    [[ -e "$source" ]] || continue
    found=1
    cp -a "$source" "$runtime_dir/"
    cp -a "$source" "$frameworks/"
  done
  [[ "$found" -eq 1 || "$pattern" == libavdevice*.dylib ]] || \
    fail "No FFmpeg library matched $ffmpeg_lib_dir/$pattern"
done
install -m 755 "$ffmpeg_bin_dir/ffmpeg" "$helpers/ffmpeg"
install -m 755 "$ffmpeg_bin_dir/ffprobe" "$helpers/ffprobe"

# The assistant edits the live project through the `or` CLI that sits beside the
# app executable, so a packaged local build carries the same CLI the checkout
# uses. The CLI links only system frameworks today; assert that here instead of
# assuming it, because a stray library path would break a moved bundle.
cli_source="${OR_CLI_BINARY:-}"
if [[ -z "$cli_source" ]]; then
  for candidate in "$repo_root/target/release/or" "$repo_root/target/debug/or"; do
    if [[ -x "$candidate" ]]; then
      cli_source="$candidate"
      break
    fi
  done
fi
[[ -n "$cli_source" ]] || fail "the or CLI is missing; build it with cargo build -p or_cli --release or set OR_CLI_BINARY"
install -m 755 "$cli_source" "$helpers/or"
while IFS= read -r dependency; do
  case "$dependency" in
    @*|/usr/lib/*|/System/Library/*) ;;
    *) fail "the or CLI has a non-system runtime dependency: $dependency" ;;
  esac
done < <(otool -L "$helpers/or" | awk 'NR > 1 {print $1}')

remove_build_rpath() {
  local binary="$1"
  if otool -l "$binary" | grep -Fq "path $ffmpeg_lib_dir "; then
    install_name_tool -delete_rpath "$ffmpeg_lib_dir" "$binary"
  fi
}

ensure_rpath() {
  local binary="$1"
  local rpath="$2"
  remove_build_rpath "$binary"
  if ! otool -l "$binary" | grep -Fq "path $rpath "; then
    install_name_tool -add_rpath "$rpath" "$binary"
  fi
}

ensure_rpath "$bridge" @loader_path
for library in "$runtime_dir"/libavcodec*.dylib "$runtime_dir"/libavformat*.dylib \
  "$runtime_dir"/libavutil*.dylib "$runtime_dir"/libswresample*.dylib \
  "$runtime_dir"/libswscale*.dylib "$runtime_dir"/libavfilter*.dylib \
  "$runtime_dir"/libavdevice*.dylib \
  "$frameworks"/libavcodec*.dylib "$frameworks"/libavformat*.dylib \
  "$frameworks"/libavutil*.dylib "$frameworks"/libswresample*.dylib \
  "$frameworks"/libswscale*.dylib "$frameworks"/libavfilter*.dylib \
  "$frameworks"/libavdevice*.dylib; do
  [[ -f "$library" && ! -L "$library" ]] || continue
  ensure_rpath "$library" @loader_path
done
ensure_rpath "$helpers/ffmpeg" @loader_path/../Frameworks
ensure_rpath "$helpers/ffprobe" @loader_path/../Frameworks

copied_external_dependency=0
macho_uuid() {
  otool -l "$1" | awk '/cmd LC_UUID/ {getline; print $2}'
}

bundle_external_dependency() {
  local binary="$1"
  local dependency="$2"
  local name="${dependency##*/}"
  local destination
  local current_id
  [[ -f "$dependency" ]] || fail "Runtime dependency is missing: $dependency"
  for destination in "$runtime_dir/$name" "$frameworks/$name"; do
    if [[ -e "$destination" ]]; then
      [[ "$(macho_uuid "$destination")" == "$(macho_uuid "$dependency")" ]] || \
        fail "Conflicting runtime dependency named $name"
    else
      cp -L "$dependency" "$destination"
      copied_external_dependency=1
    fi
    current_id="$(otool -D "$destination" | sed -n '2p')"
    if [[ "$current_id" != "@rpath/$name" ]]; then
      install_name_tool -id "@rpath/$name" "$destination"
    fi
    ensure_rpath "$destination" @loader_path
  done
  install_name_tool -change "$dependency" "@rpath/$name" "$binary"
}

bundle_external_dependencies() {
  local binary dependency
  while true; do
    copied_external_dependency=0
    for binary in "$bridge" "$helpers/ffmpeg" "$helpers/ffprobe" \
      "$runtime_dir"/*.dylib "$frameworks"/*.dylib; do
      [[ -f "$binary" && ! -L "$binary" ]] || continue
      while IFS= read -r dependency; do
        case "$dependency" in
          @*|/usr/lib/*|/System/Library/*) continue ;;
          "$ffmpeg_prefix"/*)
            # A library that was copied above keeps its install name; point the
            # binary at the bundled copy instead of leaving the build prefix in
            # its load commands.
            name="${dependency##*/}"
            if [[ -f "$runtime_dir/$name" ]]; then
              install_name_tool -change "$dependency" "@rpath/$name" "$binary"
            else
              fail "FFmpeg install-prefix dependency remains in $binary: $dependency"
            fi
            ;;
          *) bundle_external_dependency "$binary" "$dependency" ;;
        esac
      done < <(otool -L "$binary" | awk 'NR > 1 {print $1}')
    done
    [[ "$copied_external_dependency" -eq 1 ]] || break
  done
}

bundle_external_dependencies

# The app refuses to run media unless the loaded runtime reports the approved
# license, so packaging must prove it here rather than ship a GPL build that
# fails the first time a user opens the viewer or exports. libavutil has no
# non-system dependencies, which makes a ctypes load safe at package time.
bundled_license="$(python3 - "$frameworks/libavutil.dylib" <<'PY'
import ctypes
import sys

library = ctypes.CDLL(sys.argv[1])
library.avutil_license.restype = ctypes.c_char_p
print(library.avutil_license().decode())
PY
)" || fail "could not read the bundled FFmpeg license"
[[ "$bundled_license" == "LGPL version 2.1 or later" ]] || \
  fail "bundled FFmpeg is not the approved LGPL 2.1-or-later build: $bundled_license"

# Optional local transcription runtime. The release pipeline builds a pinned
# whisper.cpp and the provider adapter and points these variables at them; a
# local release bundle may reuse a debug bundle's helpers. Packaging is not
# allowed to silently omit the runtime when the caller asked for it.
whisper_cli="${OR_WHISPER_CLI_PATH:-}"
whisper_provider="${OR_WHISPER_PROVIDER_PATH:-}"
whisper_license="${OR_WHISPER_LICENSE_PATH:-}"
if [[ -n "$whisper_cli" || -n "$whisper_provider" ]]; then
  [[ -n "$whisper_cli" && -n "$whisper_provider" ]] || \
    fail "set both OR_WHISPER_CLI_PATH and OR_WHISPER_PROVIDER_PATH"
  [[ -x "$whisper_cli" ]] || fail "whisper CLI is missing or not executable: $whisper_cli"
  [[ -x "$whisper_provider" ]] || fail "whisper provider is missing or not executable: $whisper_provider"
  # One stager owns the copy on every desktop platform, so a new helper is
  # added once instead of three times.
  python3 "$repo_root/scripts/stage_desktop_runtime.py" --os macos \
    --runtime-dir "$helpers" --whisper-cli "$whisper_cli" \
    --provider "$whisper_provider" --or-cli "${OR_CLI_PATH:-}" \
    --require whisper,provider || fail "staging the transcription helpers failed"
  # This bundle's own licence. GPLv3 §4/§6 require a distributed binary to carry
# the licence and offer the corresponding source, and that is about THIS program,
# not about its dependencies — so it goes here even though the comment at the top
# of this script says third-party notices are omitted.
mkdir -p "$app/Contents/Resources"
install -m 644 "$repo_root/LICENSE" "$app/Contents/Resources/LICENSE"
cat > "$app/Contents/Resources/SOURCE.txt" <<'EOF'
OpenCut Reinforced is distributed under the GNU General Public License,
version 3 or (at your option) any later version.

The complete corresponding source for this build is the repository it was
packaged from: https://github.com/huou07/Opencut-Reinforced

The build input commit is recorded in the package's release notes. If you
received this binary without a way to obtain that source, the offer in
<https://www.gnu.org/licenses/gpl-3.0.html> section 6 applies.
EOF
notices="$app/Contents/Resources/ThirdPartyNotices/whisper.cpp"
  mkdir -p "$notices"
  if [[ -n "$whisper_license" && -f "$whisper_license" ]]; then
    cp "$whisper_license" "$notices/LICENSE"
  else
    cat > "$notices/LICENSE" <<'EOF'
MIT License

Copyright (c) 2023-2024 The ggml authors

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
EOF
  fi
  cat > "$notices/NOTICE.txt" <<'EOF'
whisper.cpp v1.9.4 is distributed under the included MIT license. The
whisper-cli helper is built from that pinned source; the OR provider adapter is
built from this repository. Model weights are not bundled and are downloaded
only after the user confirms the size, source and licence in the app.
EOF
  env -u DYLD_LIBRARY_PATH -u DYLD_FALLBACK_LIBRARY_PATH \
    -u DYLD_FRAMEWORK_PATH -u DYLD_ROOT_PATH \
    "$helpers/whisper-cli" --version >/dev/null
  test -x "$helpers/or-whisper-provider"
elif [[ "${OR_REQUIRE_TRANSCRIPTION:-0}" == "1" ]]; then
  fail "OR_REQUIRE_TRANSCRIPTION=1 but no whisper helpers were supplied"
fi

# Keep the FFmpeg licence notice with the libraries this bundle relocates. The
# app dynamically links FFmpeg, so the LGPL text and an accurate notice must
# travel with the packaged artifact rather than only living in the build tree.
ffmpeg_notices="$app/Contents/Resources/ThirdPartyNotices/FFmpeg"
mkdir -p "$ffmpeg_notices"
if [[ -f "$ffmpeg_prefix/COPYING.LGPLv2.1" ]]; then
  cp "$ffmpeg_prefix/COPYING.LGPLv2.1" "$ffmpeg_notices/COPYING.LGPLv2.1"
fi
if [[ -d "$ffmpeg_prefix/ThirdPartyNotices" ]]; then
  cp -R "$ffmpeg_prefix/ThirdPartyNotices/." "$app/Contents/Resources/ThirdPartyNotices/"
fi
cat > "$ffmpeg_notices/FFmpeg-NOTICE.txt" <<'EOF'
This application dynamically links FFmpeg under LGPL-2.1-or-later.
FFmpeg shared libraries are separate files beside the Rust bridge and may be
replaced with a compatible LGPL-compliant build under the applicable license
terms. The ffmpeg and ffprobe programs beside the application binary are built
from the same source and configuration for import, media previews and WebM
export. FFmpeg's WebM export statically links libvpx and libopus.
EOF

# A bundle built on a newer Mac must still launch on the documented minimum.
# clang records the SDK's default deployment target in every Mach-O; without
# this gate a locally built FFmpeg/whisper helper silently raises the app's
# minimum macOS version even though the Xcode project says 13.0.
python3 - "$app" "${OR_MACOS_DEPLOYMENT_TARGET:-13.0}" <<'PY'
import re
import subprocess
import sys
from pathlib import Path

bundle = Path(sys.argv[1])
target = tuple(int(part) for part in sys.argv[2].split(".")[:2])
for path in sorted(bundle.rglob("*")):
    if not path.is_file() or path.is_symlink():
        continue
    kind = subprocess.run(
        ["file", "-b", str(path)], capture_output=True, text=True
    ).stdout
    if "Mach-O" not in kind:
        continue
    output = subprocess.run(
        ["otool", "-l", str(path)], capture_output=True, text=True
    ).stdout
    minimums = re.findall(r"LC_BUILD_VERSION.*?\n.*?minos\s+([0-9.]+)", output, re.S)
    minimums += re.findall(
        r"LC_VERSION_MIN_MACOSX.*?\n.*?version\s+([0-9.]+)", output, re.S
    )
    for minimum in minimums:
        actual = tuple(int(part) for part in minimum.split(".")[:2])
        if actual > target:
            raise SystemExit(
                f"{path.relative_to(bundle)} requires macOS {minimum}, "
                f"expected {sys.argv[2]} or earlier"
            )
PY

# --- Mach-O rpath normalisation for every binary in the bundle -----------------
#
# Every Mach-O the bundle ships (helpers in Contents/MacOS, the bridge binary and
# plugin binaries inside framework Versions/A, and every framework/dylib) must
# resolve its neighbours through the bundle layout only. A binary built on this
# machine can carry the build prefix's LC_RPATH (from ~/.cargo/config.toml) or an
# absolute install name; both are rewritten with `install_name_tool` (never by
# editing bytes, which would break the Mach-O header / load commands).
macho_files() {
  local bundle="$1"
  find "$bundle" -type f \( -name '*.dylib' -o -name '*.so' \) -print
  # Main executables and helper binaries: anything with execute bit that is a
  # Mach-O file (libraries listed above). Directories that do not exist in a
  # given build are skipped.
  local directory
  for directory in "$bundle/Contents/MacOS" "$bundle/Contents/Frameworks" "$bundle/Contents/PlugIns"; do
    [[ -d "$directory" ]] || continue
    find "$directory" -type f -perm -u+x -print 2>/dev/null
  done
}

is_macho() {
  file -b "$1" 2>/dev/null | grep -q 'Mach-O'
}

normalize_macho_rpaths() {
  local binary="$1"
  local allowed="$2"
  local wanted="$3"
  is_macho "$binary" || return 0
  # Collect existing LC_RPATH entries.
  local rpaths
  rpaths="$(otool -l "$binary" 2>/dev/null | awk '/LC_RPATH/{getline; getline; sub(/^ *path */,""); sub(/ \(offset.*/,""); print}')"
  local rpath
  while IFS= read -r rpath; do
    [[ -n "$rpath" ]] || continue
    case "$rpath" in
      @loader_path|@loader_path/../Frameworks|@executable_path|@executable_path/../Frameworks|@loader_path/../Resources|@executable_path/../Resources) ;;
      *) install_name_tool -delete_rpath "$rpath" "$binary" 2>/dev/null || true ;;
    esac
  done <<< "$rpaths"
  # Add the layout rpath when this binary carries an @rpath dependency.
  if otool -L "$binary" | awk 'NR > 1 {print $1}' | grep -c '^@rpath/' >/dev/null; then
    if ! otool -l "$binary" | grep -Fq "path $wanted "; then
      install_name_tool -add_rpath "$wanted" "$binary" 2>/dev/null || true
    fi
  fi
  # An absolute install name that points inside the old prefix becomes @rpath.
  # (Wrong absolute ids cannot be repaired by deleting; such a binary is
  # rejected by the verification below.)
  local id
  id="$(otool -D "$binary" 2>/dev/null | sed -n '2p')"
  case "$id" in
    "$ffmpeg_prefix"/*|/opt/homebrew/*|/usr/local/*)
      install_name_tool -id "@rpath/$(basename "$id")" "$binary" || true ;;
  esac
  [[ -n "$allowed" ]] || true
}

# A dylib sits in Frameworks, beside the bridge: @loader_path is enough.
while IFS= read -r file; do
  is_macho "$file" || continue
  case "$file" in
    */Contents/MacOS/*)          normalize_macho_rpaths "$file" "" "@loader_path/../Frameworks" ;;
    */Contents/Frameworks/*)     normalize_macho_rpaths "$file" "" "@loader_path" ;;
    *)                           normalize_macho_rpaths "$file" "" "@loader_path" ;;
  esac
done <<< "$(macho_files "$app" | sort -u)"

# Builder paths (checkout, cargo registry, prefix) must not survive in any
# Mach-O string region; the sanitiser rewrites them to same-length /build/...
# markers after the load commands, before signing seals the bytes.
python3 "$repo_root/scripts/sanitize_bundle_paths.py" "$app" "${HOME:-}" >/dev/null

# --- Ad-hoc signing, inside-out -------------------------------------------------
#
# Apple Silicon requires every arm64 Mach-O to carry a valid code signature;
# rewriting load commands with install_name_tool strips the old signature, so
# signing happens here, after every rewrite, leaf first:
#   1. dylibs, framework versioned binaries, and helper executables
#   2. .framework bundles
#   3. PlugIns / nested bundles
#   4. the .app bundle itself (keeps its non-sandbox entitlements)
# `--deep` is deliberately not used: it signs in an undocumented order and cannot
# express this sequence.
sign_adhoc() {
  local target="$1"
  shift
  codesign --force --sign - --timestamp=none "$@" "$target"
}

signing_errors=0
# The bundle's entitlements live in the main executable's signature. Capture
# them before any leaf is rewritten/signed, then re-apply them to `or_app` and
# to the outer bundle (a re-sign without --entitlements drops audio-input,
# bookmarks and network entitlements; the sandbox key is asserted absent below).
entitlements_before="$(mktemp "${TMPDIR:-/tmp}/or-entitlements.XXXXXX")"
if codesign --display --entitlements - --xml "$helpers/or_app" >"$entitlements_before" 2>/dev/null \
   && grep -q '<plist' "$entitlements_before"; then
  :
else
  : > "$entitlements_before"
fi
# 1. Leaves: Mach-O files that are not framework/app bundles.
while IFS= read -r file; do
  is_macho "$file" || continue
  if [[ "$file" == "$helpers/or_app" && -s "$entitlements_before" ]]; then
    sign_adhoc "$file" --entitlements "$entitlements_before" || signing_errors=$((signing_errors + 1))
  else
    sign_adhoc "$file" || signing_errors=$((signing_errors + 1))
  fi
done <<< "$(macho_files "$app" | sort -u)"

# 2. Framework bundles (binary first, then the bundle directory).
if [[ -d "$frameworks" ]]; then
  for framework in "$frameworks"/*.framework; do
    [[ -d "$framework" ]] || continue
    # Any Mach-O directly in Versions/A that is not a dylib (the framework binary).
    for binary in "$framework"/Versions/*/*; do
      if [[ -f "$binary" && ! -L "$binary" ]] && is_macho "$binary"; then
        # The bundle's own seal is what codesign produces for the directory.
        :
      fi
    done
    sign_adhoc "$framework" || signing_errors=$((signing_errors + 1))
  done
fi

# 3. Nested bundles (PlugIns, .appex, helper .app).
if [[ -d "$app/Contents/PlugIns" ]]; then
  for plugin in "$app"/Contents/PlugIns/*; do
    [[ -e "$plugin" ]] || continue
    case "$plugin" in
      *.framework|*.app|*.appex|*.xpc|*.bundle|*.plugin)
        sign_adhoc "$plugin" || signing_errors=$((signing_errors + 1)) ;;
      *)
        if [[ -f "$plugin" ]] && is_macho "$plugin"; then
          sign_adhoc "$plugin" || signing_errors=$((signing_errors + 1))
        fi ;;
    esac
  done
fi
[[ "$signing_errors" -eq 0 ]] || fail "codesign reported $signing_errors failure(s) while signing $app"

# 4. The outer bundle, keeping the release entitlements (not sandboxed).
if [[ -s "$entitlements_before" ]]; then
  codesign --force --sign - --timestamp=none --entitlements "$entitlements_before" "$app"
else
  codesign --force --sign - --timestamp=none "$app"
fi

codesign --verify --deep --strict --verbose=2 "$app"
# spctl returns "rejected" for an ad-hoc signed, non-notarized bundle; log it as
# information rather than a failure (Gatekeeper's first-open flow handles it).
if command -v spctl >/dev/null 2>&1; then
  spctl -a -vv "$app" 2>&1 | sed 's/^/spctl: /' || true
fi
# The Developer Preview runs unsandboxed: the in-editor assistant starts the
# local DeepSeek Harness and its `or mcp` bridge, which App Sandbox cannot
# grant (see docs/adr/0009-assistant-panel-and-harness-boundary.md). A stale
# sandbox entitlement would still be a signing regression, so assert its
# absence rather than its presence.
sandbox_entitlement="$(codesign --display --entitlements - --xml "$app" 2>/dev/null | \
  python3 -c 'import plistlib, sys
raw = sys.stdin.buffer.read()
print(plistlib.loads(raw).get("com.apple.security.app-sandbox", False) if raw.strip() else False)' || echo False)"
[[ "$sandbox_entitlement" != True ]] || fail "The app is still sandboxed, so the local assistant host cannot start: $app"
if [[ -s "$entitlements_before" ]]; then
  for entitlement in com.apple.security.device.audio-input com.apple.security.network.client com.apple.security.network.server; do
    if ! codesign --display --entitlements - --xml "$app" 2>/dev/null | grep -q "$entitlement"; then
      fail "The app lost the $entitlement entitlement during signing"
    fi
  done
fi
rm -f "$entitlements_before"

# --- Bundle verification ----------------------------------------------------------
check_relocated() {
  local binary="$1"
  if otool -L "$binary" | grep -Fq "$ffmpeg_prefix"; then
    fail "Absolute FFmpeg cache reference remains in dependencies: $binary"
  fi
  if otool -l "$binary" | grep -Fq "$ffmpeg_prefix"; then
    fail "Absolute FFmpeg cache reference remains in run paths: $binary"
  fi
}

check_bundled_dependencies() {
  local binary dependency
  while IFS= read -r binary; do
    is_macho "$binary" || continue
    while IFS= read -r dependency; do
      case "$dependency" in
        @rpath/*|@loader_path/*|@executable_path/*|/usr/lib/*|/System/Library/*) ;;
        *) fail "Non-system absolute runtime dependency remains in $binary: $dependency" ;;
      esac
    done < <(otool -L "$binary" | awk 'NR > 1 {print $1}')
    # Every LC_RPATH must stay inside the bundle layout.
    local rpath
    while IFS= read -r rpath; do
      [[ -n "$rpath" ]] || continue
      case "$rpath" in
        @loader_path|@loader_path/../Frameworks|@executable_path|@executable_path/../Frameworks|@loader_path/../Resources|@executable_path/../Resources) ;;
        *) fail "External LC_RPATH remains in $binary: $rpath" ;;
      esac
    done < <(otool -l "$binary" 2>/dev/null | awk '/LC_RPATH/{getline; getline; sub(/^ *path */,""); sub(/ \(offset.*/,""); print}')
    if otool -L "$binary" | grep -Fq "$ffmpeg_prefix"; then
      fail "Absolute FFmpeg cache reference remains in dependencies: $binary"
    fi
    if otool -l "$binary" | grep -Fq "$ffmpeg_prefix"; then
      fail "Absolute FFmpeg cache reference remains in run paths: $binary"
    fi
  done <<< "$(macho_files "$app" | sort -u)"
}

check_bundled_dependencies

# Architecture, deployment target, forbidden paths/names, and stray builder
# home strings across every Mach-O in the bundle.
python3 - "$app" "${OR_MACOS_DEPLOYMENT_TARGET:-13.0}" <<'PY2'
import re
import subprocess
import sys
from pathlib import Path

bundle = Path(sys.argv[1])
target = tuple(int(part) for part in sys.argv[2].split(".")[:2])
# A builder HOME path is what must not survive in a binary's string region
# (`/Users/<name>`, `/home/<name>`). `/opt/homebrew/bin`, `/usr/local/bin` and
# `Library/Caches` are legitimate constants in the shipping code (optional-tool
# search directories of the macOS adapter, its cache root) and are allowed in
# strings; they are still forbidden in load commands (dependencies/rpaths)
# below.
builder_home = re.compile(rb"/(?:Users|home)/[A-Za-z0-9._-]+")
problems = []


def macho_paths(root: Path):
    for path in sorted(root.rglob("*")):
        if path.is_symlink() or not path.is_file():
            continue
        try:
            with path.open("rb") as handle:
                magic = handle.read(4)
        except OSError:
            continue
        # Mach-O thin (arm64/x86_64) or fat magic.
        if magic in (b"\xcf\xfa\xed\xfe", b"\xce\xfa\xed\xfe", b"\xfe\xed\xfa\xcf", b"\xfe\xed\xfa\xce") or magic in (
            b"\xca\xfe\xba\xbe", b"\xbe\xba\xfe\xca"
        ):
            yield path


for path in macho_paths(bundle):
    relative = path.relative_to(bundle)
    if path.name in ("libdartjni.so",):
        problems.append(f"{relative}: Android JNI asset in a macOS bundle")
    archs = subprocess.run(["lipo", "-archs", str(path)], capture_output=True, text=True).stdout.split()
    if archs != ["arm64"]:
        problems.append(f"{relative}: architectures {archs}, expected ['arm64'] only")
    output = subprocess.run(["otool", "-l", str(path)], capture_output=True, text=True).stdout
    minimums = re.findall(r"LC_BUILD_VERSION.*?\n.*?minos\s+([0-9.]+)", output, re.S)
    minimums += re.findall(r"LC_VERSION_MIN_MACOSX.*?\n.*?version\s+([0-9.]+)", output, re.S)
    for minimum in minimums:
        actual = tuple(int(part) for part in minimum.split(".")[:2])
        if actual > target:
            problems.append(f"{relative}: requires macOS {minimum}, expected {sys.argv[2]} or earlier")
    dependencies = subprocess.run(["otool", "-L", str(path)], capture_output=True, text=True).stdout
    for line in dependencies.splitlines()[1:]:
        token = line.strip().split(" ")[0]
        for bad in (b"/opt/homebrew", b"/usr/local", b"/Users/", b"Library/Caches"):
            if bad.decode() in token:
                problems.append(f"{relative}: dependency names a builder path: {token}")
    data = path.read_bytes()
    for match in sorted(set(builder_home.findall(data))):
        if match in (b"/Users/Shared",):
            continue
        problems.append(f"{relative}: contains builder home string {match.decode()!r}")

# The macOS adapter's own constants must survive the builder-home rewrite: a
# rewritten `/opt/homebrew/bin` made the packaged app unable to find a harness
# installed through Homebrew (codex-acp/pi-acp/opencode, and `node` for their
# shebangs) when launched from Finder, and `Library/Cachxx` pointed the cache
# root at a folder that does not exist.
bridge = bundle / "Contents/Frameworks/or_app_bridge.framework/Versions/A/or_app_bridge"
if bridge.is_file():
    bridge_data = bridge.read_bytes()
    for needed in (b"/opt/homebrew/bin", b"/usr/local/bin", b"Library/Caches"):
        if needed not in bridge_data:
            problems.append(
                f"or_app_bridge lost its code constant {needed.decode()!r} "
                "(a sanitiser rewrite of `/opt/homebrew`/`/usr/local`/`Library/Caches` breaks harness discovery and the cache root)"
            )

if problems:
    raise SystemExit("BUNDLE VERIFICATION FAILED:\n" + "\n".join(problems))
print(f"bundle Mach-O checks passed: {len(list(macho_paths(bundle)))} Mach-O files, arm64 only, minos <= {sys.argv[2]}")
PY2

encoders="$(env -u DYLD_LIBRARY_PATH -u DYLD_FALLBACK_LIBRARY_PATH \
  -u DYLD_FRAMEWORK_PATH -u DYLD_ROOT_PATH \
  "$helpers/ffmpeg" -hide_banner -encoders)"
for encoder in h264_videotoolbox hevc_videotoolbox prores_videotoolbox prores; do
  if ! printf '%s\n' "$encoders" | awk -v e="$encoder" '$2 == e {found = 1} END {exit !found}'; then
    fail "Bundled FFmpeg has no $encoder encoder"
  fi
done
printf '%s\n' "$encoders" | grep -Eq '[[:space:]]aac[[:space:]]' || fail "Bundled FFmpeg has no AAC encoder"
muxers="$(env -u DYLD_LIBRARY_PATH -u DYLD_FALLBACK_LIBRARY_PATH \
  -u DYLD_FRAMEWORK_PATH -u DYLD_ROOT_PATH \
  "$helpers/ffmpeg" -hide_banner -muxers)"
for muxer in matroska mov mp4 webm image2 image2pipe wav; do
  if ! printf '%s\n' "$muxers" | awk -v muxer="$muxer" \
    '$1 ~ /^E/ && $2 == muxer {found = 1} END {exit !found}'; then
    fail "Bundled FFmpeg has no required $muxer muxer"
  fi
done
env -u DYLD_LIBRARY_PATH -u DYLD_FALLBACK_LIBRARY_PATH \
  -u DYLD_FRAMEWORK_PATH -u DYLD_ROOT_PATH \
  "$helpers/ffprobe" -hide_banner -version >/dev/null
probe_decoders="$(env -u DYLD_LIBRARY_PATH -u DYLD_FALLBACK_LIBRARY_PATH \
  -u DYLD_FRAMEWORK_PATH -u DYLD_ROOT_PATH \
  "$helpers/ffprobe" -hide_banner -decoders)"
for codec in png mjpeg webp tiff exr; do
  if ! printf '%s\n' "$probe_decoders" | awk -v codec="$codec" \
    '$1 ~ /^V/ && $2 == codec {found = 1} END {exit !found}'; then
    fail "Bundled FFmpeg cannot probe the required $codec still-image codec"
  fi
done
probe_formats="$(env -u DYLD_LIBRARY_PATH -u DYLD_FALLBACK_LIBRARY_PATH \
  -u DYLD_FRAMEWORK_PATH -u DYLD_ROOT_PATH \
  "$helpers/ffprobe" -hide_banner -formats)"
for demuxer in image2 image2pipe; do
  if ! printf '%s\n' "$probe_formats" | awk -v format="$demuxer" \
    '$1 ~ /D/ && $2 == format {found = 1} END {exit !found}'; then
    fail "Bundled FFmpeg cannot read the required $demuxer image format"
  fi
done
env -u DYLD_LIBRARY_PATH -u DYLD_FALLBACK_LIBRARY_PATH \
  -u DYLD_FRAMEWORK_PATH -u DYLD_ROOT_PATH \
  python3 -c 'import ctypes, sys; ctypes.CDLL(sys.argv[1])' "$bridge"

echo "Packaged and verified local macOS app: $app"
