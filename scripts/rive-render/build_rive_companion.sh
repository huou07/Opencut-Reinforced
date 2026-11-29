#!/usr/bin/env bash
# Build the rive-render companion against a pinned rive-runtime checkout.
#
# This is a BUILD script, not a runtime dependency: nothing here runs when OR
# starts, and OR works with no Rive runtime installed at all. The helper it
# produces is what `crates/or_core/src/external_tools.rs` probes and launches.
#
# Inputs:
#   RIVE_RUNTIME_SRC   an rive-runtime checkout at the pinned tag (required)
#   RIVE_RUNTIME_OUT   the directory the runtime's own build wrote (default:
#                      $RIVE_RUNTIME_SRC/tests/out/release)
#   OR_RIVE_OUT        where the helper lands (default: this script's own folder,
#                      which is the folder OR puts on PATH when it runs the job)
#
# The pinned tag lives in one place — RIVE_RUNTIME_TAG below — so a version bump
# is one edit and the compatibility check in the product can name the same string.
set -euo pipefail

RIVE_RUNTIME_TAG="runtime-v0.1.830"
RIVE_RUNTIME_SRC="${RIVE_RUNTIME_SRC:?RIVE_RUNTIME_SRC must name an rive-runtime checkout}"
RIVE_RUNTIME_OUT="${RIVE_RUNTIME_OUT:-$RIVE_RUNTIME_SRC/tests/out/release}"
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
OR_RIVE_OUT="${OR_RIVE_OUT:-$here}"

if [[ ! -f "$RIVE_RUNTIME_OUT/librive.a" ]]; then
  echo "no runtime libraries under $RIVE_RUNTIME_OUT" >&2
  echo "build them first:  cd \"$RIVE_RUNTIME_SRC/tests\" && ../build/build_rive.sh release" >&2
  exit 2
fi

mkdir -p "$OR_RIVE_OUT"
cxx="${CXX:-clang++}"
# -flto is not an optimisation here: the runtime's release objects are LLVM
# bitcode, so a link without it cannot read them at all.
lto=(-flto)
platform_libs=()
# These are not preferences: they are the macros the runtime's own build defines,
# read out of `tests/out/release/rive.make` (`DEFINES +=`). A feature macro that
# changes a class layout and is defined on one side only is an ODR violation, and
# its symptom is a `std::bad_alloc` deep inside an artboard rather than a link
# error — so they are copied from the build that produced the archives.
feature_defs=(-DWITH_RIVE_TOOLS -DWITH_RIVE_TEXT -DRIVE_CANVAS -DWITH_RIVE_LAYOUT
              -DRIVE_DESKTOP_GL -DORE_BACKEND_GL -DRIVE_ORE -DYOGA_EXPORT=
              -D_RIVE_INTERNAL_ -DRELEASE -DNDEBUG
              "-DOR_RIVE_RUNTIME_TAG=\"$RIVE_RUNTIME_TAG\""
              "-DOR_RIVE_RUNTIME_VERSION=\"${RIVE_RUNTIME_TAG#runtime-v}\"")
platform_defs=()
case "$(uname -s)" in
  Darwin)
    # Metal is not an OpenGL framework: the surface links Metal and Foundation, while
    # the runtime's harfbuzz needs CoreText/CoreGraphics for shaping. OpenGL stays
    # because the archive's GL backend is compiled in and referenced even when nothing
    # calls it.
    platform_libs=(-framework OpenGL -framework Metal -framework Foundation
                   -framework CoreFoundation -framework CoreText -framework CoreGraphics
                   -framework ApplicationServices -framework QuartzCore)
    platform_defs=(-DRIVE_APPLE)
    ;;
  Linux)
    platform_libs=(-lEGL -lGL)
    platform_defs=(-DRIVE_LINUX)
    ;;
  MINGW*|MSYS*|CYGWIN*)
    platform_libs=(-lopengl32 -lgdi32 -luser32)
    platform_defs=(-DRIVE_WINDOWS)
    ;;
  *)
    echo "unsupported platform: $(uname -s)" >&2
    exit 3
    ;;
esac

sources=("$here/main.cpp" "$here/surface.cpp")
case "$(uname -s)" in
  Darwin)
    # Objective-C++ is required by the Metal surface; there is no C++ equivalent.
    sources+=("$here/surface_metal.mm")
    ;;
  *)
    sources+=("$here/surface_gl.cpp")
    ;;
esac

"$cxx" -std=c++17 -O2 "${lto[@]}" "${feature_defs[@]}" "${platform_defs[@]}" \
  "${sources[@]}" \
  -I"$RIVE_RUNTIME_SRC/include" \
  -I"$RIVE_RUNTIME_SRC/renderer/include" \
  -I"$RIVE_RUNTIME_SRC/renderer/glad" \
  -I"$RIVE_RUNTIME_SRC/renderer/glad/include" \
  "$RIVE_RUNTIME_OUT/librive.a" \
  "$RIVE_RUNTIME_OUT/librive_pls_renderer.a" \
  "$RIVE_RUNTIME_OUT/librive_decoders.a" \
  "$RIVE_RUNTIME_OUT/librive_yoga.a" \
  "$RIVE_RUNTIME_OUT/librive_harfbuzz.a" \
  "$RIVE_RUNTIME_OUT/librive_sheenbidi.a" \
  "$RIVE_RUNTIME_OUT/liblibpng.a" \
  "$RIVE_RUNTIME_OUT/liblibwebp.a" \
  "$RIVE_RUNTIME_OUT/liblibjpeg.a" \
  "$RIVE_RUNTIME_OUT/libzlib.a" \
  "${platform_libs[@]}" \
  -o "$OR_RIVE_OUT/rive-render"

echo "built $OR_RIVE_OUT/rive-render against $RIVE_RUNTIME_TAG"
