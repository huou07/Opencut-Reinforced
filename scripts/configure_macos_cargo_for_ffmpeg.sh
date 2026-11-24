#!/usr/bin/env bash
# Pins every Rust build in this checkout to the packaged FFmpeg prefix.
#
# The Linux twin writes a `$ORIGIN` rpath because the bundled libraries sit
# beside the binaries that load them. Nothing sits beside a cargo test binary on
# macOS, so this writes an absolute rpath instead, and that difference is the
# whole point of the file rather than an accident of style.
#
# Why the loader variable cannot do this job: SIP strips `DYLD_*` from every
# protected executable, and `/bin/bash` and `/usr/bin/timeout` are both
# protected. `bash scripts/acceptance.sh` loses the variable the moment bash
# starts, and an export inside the script is stripped again by the `timeout`
# that wraps every lane. Measured on an Apple M5:
#
#   DYLD_FALLBACK_LIBRARY_PATH=/tmp/x /opt/homebrew/bin/python3 -c 'print(…)'  -> /tmp/x
#   DYLD_FALLBACK_LIBRARY_PATH=/tmp/x /bin/echo "[$DYLD_FALLBACK_LIBRARY_PATH]" -> []
#   DYLD_FALLBACK_LIBRARY_PATH=/tmp/x /usr/bin/timeout 10 /opt/homebrew/bin/python3 … -> <absent>
#
# A direct `cargo test` still works with the variable because `cargo` itself is
# unprotected and passes it on; anything a shell script runs does not.
set -euo pipefail

prefix="${1:-${FFMPEG_INSTALL_PREFIX:-}}"
if [[ -z "$prefix" ]]; then
  echo "usage: $0 <ffmpeg-install-prefix>" >&2
  exit 2
fi
if [[ ! -d "$prefix/lib/pkgconfig" ]]; then
  echo "the FFmpeg prefix has no pkg-config directory: $prefix/lib/pkgconfig" >&2
  exit 2
fi
prefix="$(cd "$prefix" && pwd)"

mkdir -p "$HOME/.cargo"
# The absolute rpath is the load-bearing line. `FFMPEG_DIR` decides which prefix
# the build links against (PKG_CONFIG_PATH alone loses to Homebrew, because
# ffmpeg-sys prepends /opt/homebrew/lib/pkgconfig when it is not already there),
# and the rpath decides which copy the resulting binary loads at run time.
cat > "$HOME/.cargo/config.toml" <<CONFIG
[build]
rustflags = ["-C", "link-arg=-Wl,-rpath,$prefix/lib"]

[env]
FFMPEG_DIR = { value = "$prefix", force = true }
PKG_CONFIG_PATH = { value = "$prefix/lib/pkgconfig", force = true }
CONFIG

for library in avcodec avformat avutil swresample swscale; do
  if [[ ! -f "$prefix/lib/pkgconfig/lib$library.pc" ]]; then
    echo "the FFmpeg prefix is missing lib$library.pc" >&2
    exit 2
  fi
  if [[ "$(PKG_CONFIG_PATH="$prefix/lib/pkgconfig" pkg-config --variable=prefix "lib$library")" != "$prefix" ]]; then
    echo "lib$library.pc does not point at $prefix" >&2
    exit 2
  fi
done

echo "CARGO_FFMPEG_PREFIX=$prefix"
