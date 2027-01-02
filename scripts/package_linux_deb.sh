#!/usr/bin/env bash
set -euo pipefail
umask 022

if [[ "$#" -ne 3 ]]; then
  echo "usage: package_linux_deb.sh <linux-bundle> <output.deb> <40-character-source-sha>" >&2
  exit 2
fi

bundle="$1"
output="$2"
source_sha="$3"
package_name="opencut-reinforced"
desktop_entry="io.github.huou07.or_app.desktop"
script_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
repo_root="$(cd -- "$script_dir/.." && pwd)"

[[ "$source_sha" =~ ^[0-9a-f]{40}$ ]] || { echo "source SHA must be 40 lowercase hexadecimal characters" >&2; exit 2; }

# Preconditions are checked by a reporter rather than bare `test` calls, and all
# failures are reported at once. A bare `test -x` under `set -e` exits with no
# output at all, so a missing bundle file presents as "the step failed in 13 ms
# and printed nothing" — which is what happened here and cost a full CI round to
# even locate. A packaging script that cannot say what it is missing is its own
# defect, separate from whatever it was missing.
missing=()

require_file() {  # path, kind (executable|non-empty)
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
  command -v "$1" >/dev/null 2>&1 || missing+=("missing tool on PATH: $1 (install the package that provides it)")
}

require_file "$repo_root/flatpak/io.github.huou07.or_app.metainfo.xml" non-empty
for icon_size in 16 32 48 64 128 256 512; do
  require_file "$repo_root/apps/or_app/linux/packaging/icons/io.github.huou07.or_app-$icon_size.png" non-empty
done

if [[ ! -d "$bundle" ]]; then
  echo "packaging failed: the Flutter Linux bundle does not exist: $bundle" >&2
  echo "  build it first, for example: (cd apps/or_app && flutter build linux --debug)" >&2
  exit 1
fi

require_file "$bundle/or_app" executable
require_file "$bundle/ffmpeg" executable
require_file "$bundle/ffprobe" executable
# A release build carries the SAME payload as the Flatpak: the staged web editor
# (data/web), the `or` CLI and the bundled Whisper engine+adapter. The debug
# verification lane packages its debug bundle without them (the 2026-12-30
# clean-machine audit found the release lane had never staged data/web, so a
# CI-built .deb could not serve the Web Remote); OR_REQUIRE_RELEASE_PAYLOAD=1,
# set by the release job, makes the requirements hard there.
if [[ "${OR_REQUIRE_RELEASE_PAYLOAD:-0}" == "1" ]]; then
  require_file "$bundle/or" executable
  require_file "$bundle/whisper-cli" executable
  require_file "$bundle/or-whisper-provider" executable
  require_file "$bundle/data/web/index.html" non-empty
  require_file "$bundle/data/web/main.dart.js" non-empty
fi
require_tool dpkg-deb
require_tool dpkg-shlibdeps
require_tool readelf
require_tool desktop-file-validate

# The licence file list lives in stage_codec_licences.sh, which is what every
# job calls to create it. Asking that script to verify keeps the requirement and
# the producer on one list: this script used to carry its own copy, which is how
# it came to demand files no platform-verification job was staging.
if ! bash "$script_dir/stage_codec_licences.sh" verify "$bundle"; then
  missing+=("the packaged licence tree is incomplete (listed above)")
fi

if (( ${#missing[@]} )); then
  echo "packaging failed: $(( ${#missing[@]} )) precondition(s) not met for $bundle" >&2
  printf '  %s\n' "${missing[@]}" >&2
  cat >&2 <<'HINT'

  The licences/ tree is staged by the CI job, not by this script. A bundle built
  by hand will not have it. In .github/workflows/platform-verification.yml the
  "Package FFmpeg beside the desktop probe" step calls
  scripts/stage_codec_licences.sh; if a licences/ file is reported missing above,
  check that step rather than this one.
HINT
  exit 1
fi

desktop-file-validate "$repo_root/apps/or_app/linux/packaging/$desktop_entry"

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
stage="$work/debian/$package_name"
runtime="$stage/opt/opencut-reinforced"
mkdir -p "$stage/DEBIAN" "$stage/usr/share/applications" "$stage/usr/share/doc/$package_name" "$runtime"
cp -a "$bundle/." "$runtime/"
# Strip any builder home-directory path embedded in Rust/FFmpeg/Flutter metadata
# and normalise every ELF RUNPATH to the install layout, so release bytes carry
# no personal build path and no dependency on the build tree or a dev JDK.
# `OR_BUILDER_HOME` names the real builder home when the packaging step runs
# under a sandboxed HOME (the local lane's `deb-home`); the script also reads
# the homes out of the payload itself, so both paths are covered.
builder_homes=()
[[ -n "${OR_BUILDER_HOME:-}" ]] && builder_homes+=("$OR_BUILDER_HOME")
[[ -n "${HOME:-}" ]] && builder_homes+=("$HOME")
python3 "$repo_root/scripts/sanitize_bundle_paths.py" "$runtime" "${builder_homes[@]}"
if grep -rlE '/(home|Users)/[A-Za-z0-9._-]+/' "$runtime" >/dev/null 2>&1; then
  echo "packaging failed: a builder home path survived sanitisation:" >&2
  grep -rlE '/(home|Users)/[A-Za-z0-9._-]+/' "$runtime" >&2 | sed 's/^/  /' >&2
  exit 1
fi
while IFS= read -r -d '' binary; do
  readelf -h "$binary" >/dev/null 2>&1 || continue
  runpath="$(readelf -d "$binary" 2>/dev/null | sed -nE 's/.*\((RUNPATH|RPATH)\).*\[([^]]*)\].*/\2/p')"
  [[ -z "$runpath" ]] && continue
  if [[ "$runpath" != \$ORIGIN* ]]; then
    echo "packaging failed: $binary carries a RUNPATH outside the payload: $runpath" >&2
    exit 1
  fi
done < <(find "$runtime" -type f -print0)
# The Android JNI asset (libdartjni.so) is a transitive `jni` FFI plugin on
# Linux that links libjvm.so (a host JDK). Nothing on Linux loads it and a
# clean machine has no JDK, so it must not ship (2026-12-30 audit). The build
# drops it from the Linux bundle; this is the packaging-level guard that fails
# loudly if a bundle still carries the file or an ELF that needs libjvm.so.
rm -f "$runtime/lib/libdartjni.so" "$runtime/lib/libdartjni.so.*"
if [[ -e "$runtime/lib/libdartjni.so" ]]; then
  echo "packaging failed: libdartjni.so could not be removed from the payload" >&2
  exit 1
fi
while IFS= read -r -d '' binary; do
  readelf -h "$binary" >/dev/null 2>&1 || continue
  if readelf -d "$binary" 2>/dev/null | grep -q 'libjvm\.so'; then
    echo "packaging failed: $binary needs libjvm.so (a host JDK), which a clean machine does not have" >&2
    exit 1
  fi
done < <(find "$runtime" -type f -print0)
# Flutter's build tree can carry owner-only (0700) directory modes; a package
# installed on a fresh machine must let the desktop user traverse /opt and read
# the payload, so normalise the copied tree before building the archive.
chmod -R u+rwX,go+rX "$runtime"
rm -f "$runtime/ffmpeg-link-probe"
install -m 644 "$repo_root/apps/or_app/linux/packaging/$desktop_entry" "$stage/usr/share/applications/$desktop_entry"
install -Dm644 "$repo_root/flatpak/io.github.huou07.or_app.metainfo.xml" "$stage/usr/share/metainfo/io.github.huou07.or_app.metainfo.xml"
for icon_size in 16 32 48 64 128 256 512; do
  install -Dm644 "$repo_root/apps/or_app/linux/packaging/icons/io.github.huou07.or_app-$icon_size.png" \
    "$stage/usr/share/icons/hicolor/${icon_size}x${icon_size}/apps/io.github.huou07.or_app.png"
done
if command -v appstreamcli >/dev/null 2>&1; then
  appstreamcli validate --no-net "$repo_root/flatpak/io.github.huou07.or_app.metainfo.xml"
fi
install -m 644 "$repo_root/LICENSE" "$stage/usr/share/doc/$package_name/copyright"
# GPLv3 §6: a binary distribution must be accompanied by the offer of its
# corresponding source. Debian packaging keeps that in the same doc directory.
cat > "$stage/usr/share/doc/$package_name/SOURCE.txt" <<'EOF'
OpenCut Reinforced is distributed under the GNU General Public License,
version 3 or (at your option) any later version.

The complete corresponding source for this build is the repository it was
packaged from: https://github.com/huou07/Opencut-Reinforced
EOF
chmod 644 "$stage/usr/share/doc/$package_name/SOURCE.txt"

mkdir -p "$work/debian"
cat > "$work/debian/control" <<'CONTROL'
Source: opencut-reinforced
Section: video
Priority: optional
Maintainer: Opencut Reinforced contributors <huou07@users.noreply.github.com>
Standards-Version: 4.6.2

Package: opencut-reinforced
Architecture: amd64
Depends: ${shlibs:Depends}
Description: Open-source cross-platform video editor
 Developer Preview build tested on Debian 13 and Ubuntu 24.04 amd64.
CONTROL

package_executables=()
while IFS= read -r -d '' binary; do
  if readelf -h "$binary" >/dev/null 2>&1; then
    relative_binary="$(realpath --relative-to="$work" "$binary")"
    package_executables+=("-e$relative_binary")
  fi
done < <(find "$runtime" -type f -print0)
test "${#package_executables[@]}" -gt 0
dependency_output="$(cd "$work" && dpkg-shlibdeps -O --ignore-missing-info -S"debian/$package_name" -l"$runtime/lib" "${package_executables[@]}")"
dependencies="$(sed -n 's/^shlibs:Depends=//p' <<< "$dependency_output")"
test -n "$dependencies"
# Flutter loads EGL at runtime, so dpkg-shlibdeps cannot discover this dependency.
dependencies+=", libegl1, libgles2"

# A package has to carry the release it belongs to: a 0.1.4 download must
# install as 0.1.4 so users can match what `dpkg -l` reports to the release
# notes. The source suffix keeps two builds of one version distinguishable.
app_version="$(sed -nE 's/^version:[[:space:]]*([^+[:space:]]+).*/\1/p' "$repo_root/apps/or_app/pubspec.yaml" | head -1)"
[[ "$app_version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || {
  echo "apps/or_app/pubspec.yaml does not start with a release version: '$app_version'" >&2
  exit 2
}
version="$app_version+$(cut -c1-12 <<< "$source_sha")"
{
  printf 'Package: %s\n' "$package_name"
  printf 'Version: %s\n' "$version"
  printf 'Section: video\n'
  printf 'Priority: optional\n'
  printf 'Architecture: amd64\n'
  printf 'Maintainer: Opencut Reinforced contributors <huou07@users.noreply.github.com>\n'
  printf 'Homepage: https://github.com/huou07/Opencut-Reinforced\n'
  printf 'Depends: %s\n' "$dependencies"
  # The Flatpak bundles espeak-ng for the voiceover "Installed voices" channel;
  # the .deb gets the same out of the box through apt's default Recommends
  # install (2026-12-30: one-click setup parity). The app still works without it
  # (local VieNeu engine) and says so when the option is absent.
  printf 'Recommends: espeak-ng\n'
  printf 'Description: Open-source cross-platform video editor\n'
  printf ' Developer Preview build tested on Debian 13 and Ubuntu 24.04 amd64.\n'
} > "$stage/DEBIAN/control"

mkdir -p "$(dirname -- "$output")"
dpkg-deb --build --root-owner-group -Zxz -z6 "$stage" "$output"
dpkg-deb --info "$output"
package_entries="$(dpkg-deb --contents "$output")"
# SOURCE.txt is on this list because the packaging step PROMISED it and nothing checked.
# The CI container re-run on 2026-12-03 reported
#   the installed package offers no source at /usr/share/doc/opencut-reinforced/SOURCE.txt
# half an hour after the package was built, and this loop is the place that could have said
# so at build time. A file this script writes and no step reads is a file nobody knows about.
for entry in "usr/share/applications/$desktop_entry" "usr/share/metainfo/io.github.huou07.or_app.metainfo.xml" "usr/share/icons/hicolor/256x256/apps/io.github.huou07.or_app.png" "usr/share/doc/$package_name/copyright" "usr/share/doc/$package_name/SOURCE.txt" "opt/opencut-reinforced/or_app"; do
  grep -F "./$entry" <<< "$package_entries"
done
for notice in licenses/FFmpeg/COPYING.LGPLv2.1 licenses/FFmpeg/FFmpeg-NOTICE.txt licenses/Opus/COPYING licenses/libvpx/LICENSE licenses/libvpx/PATENTS; do
  grep -F "/opt/opencut-reinforced/$notice" <<< "$package_entries"
done
