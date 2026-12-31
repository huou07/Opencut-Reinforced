#!/usr/bin/env bash
# shellcheck disable=SC2016,SC2129
# Build the pinned multi-vendor encoder dependencies for the Windows LGPL FFmpeg:
#
#   - Intel oneVPL (libvpl) dispatcher, built STATIC with MSVC -> vpl.lib +
#     vpl.pc + include/vpl. Static linking means there is no libvpl.dll for a
#     non-Intel machine to miss at start (no 0xc0000135); a QSV probe open on
#     a machine without an Intel GPU fails cleanly.
#   - SVT-AV1, built STATIC with MSVC -> SvtAv1Enc.lib + SvtAv1Enc.pc. The
#     universal software AV1 encoder (BSD-3-Clause, LGPL-compatible).
#   - AMD AMF headers only (AMF/core/Version.h). FFmpeg's amfenc loads the
#     driver's amfrt64.dll at run time, so no AMF library is linked and no
#     DLL is needed on a non-AMD machine. The headers come from the MSYS2
#     `mingw-w64-clang-x86_64-amf-headers` package (GPUOpen AMF release);
#     the script refuses to run without them.
#
# It must run under MSYS2 (CLANG64) bash with the MSVC x64 environment already
# imported (vcvars64.bat), exactly like scripts/build_desktop_export_codecs.sh
# windows. Environment:
#
#   OR_BUILD_ROOT     scratch directory (CI: $RUNNER_TEMP)
#   OR_VPL_PREFIX     output: static oneVPL install  (default $OR_BUILD_ROOT\vpl-install)
#   OR_SVT_AV1_PREFIX output: static SVT-AV1 install (default $OR_BUILD_ROOT\svt-av1-install)
#   OR_AMF_INCLUDE_DIR output: folder holding AMF/   (default $OR_BUILD_ROOT\amf-include)
#   OR_GPU_CODECS_ONLY_VPL / OR_GPU_CODECS_ONLY_SVT  set to 1 to rebuild one part
set -euo pipefail
build_root="${OR_BUILD_ROOT:-${RUNNER_TEMP:-}}"
if [[ -z "$build_root" ]]; then
  echo "OR_BUILD_ROOT or RUNNER_TEMP must name a scratch directory" >&2
  exit 2
fi
temp="$(cygpath -u "$build_root")"
vpl_prefix="${OR_VPL_PREFIX:-$build_root\\vpl-install}"
svt_prefix="${OR_SVT_AV1_PREFIX:-$build_root\\svt-av1-install}"
amf_include="${OR_AMF_INCLUDE_DIR:-$build_root\\amf-include}"

vpl_version="2.17.0"
vpl_sha256="980d9f3f1dbecc7cbc28b0ff0c0647f925cbaf72844c85515b69b89e9603c35d"
vpl_url="https://github.com/intel/oneVPL/archive/refs/tags/v$vpl_version.zip"
svt_version="4.3.1"
svt_sha256="f2ac2447820c5b62373b215c061863260fb3be23071f875b16f674be54b08ce8"
svt_url="https://github.com/AOMediaCodec/SVT-AV1/archive/refs/tags/v$svt_version.zip"

if command -v bsdtar >/dev/null 2>&1; then unzip_cmd=bsdtar; else unzip_cmd=unzip; fi

log="$temp/gpu-codecs.log"
: > "$log"
record_env() {
  echo "$1" >> "$temp/gpu-codecs-env.txt"
  if [[ -n "${GITHUB_ENV:-}" ]]; then echo "$1" >> "$GITHUB_ENV"; fi
}
: > "$temp/gpu-codecs-env.txt"

cmake_bin="$(command -v cmake.exe || command -v cmake || true)"
if [[ -z "$cmake_bin" ]]; then
  echo "cmake must be on PATH (Windows CMake via winget or VS BuildTools)" >&2
  exit 2
fi
ninja_bin="$(command -v ninja.exe || command -v ninja || true)"
generator="Visual Studio 17 2022"
compiler_args=()
if [[ -n "$ninja_bin" ]]; then
  generator="Ninja"
  # MSYS2's clang64 bin may sit first on PATH; pin cl.exe so the static
  # archives are MSVC-built (link.exe consumes them directly).
  compiler_args=(-DCMAKE_C_COMPILER=cl.exe -DCMAKE_CXX_COMPILER=cl.exe)
fi

fetch() {
  local url="$1" out="$2" expected="$3"
  if [[ ! -f "$out" ]] || [[ "$(sha256sum "$out" | awk '{print $1}')" != "$expected" ]]; then
    curl --fail --location --silent --show-error --retry 5 --retry-all-errors --max-time 600 "$url" --output "$out"
  fi
  echo "$expected  $out" | sha256sum --check --status
}

# ---- Intel oneVPL (static dispatcher) --------------------------------------
if [[ "${OR_GPU_CODECS_ONLY_SVT:-0}" != "1" ]]; then
  vpl_zip="$temp/onevpl-$vpl_version.zip"
  fetch "$vpl_url" "$vpl_zip" "$vpl_sha256"
  vpl_src="$temp/libvpl-$vpl_version"
  if [[ ! -d "$vpl_src" ]]; then "$unzip_cmd" -xf "$vpl_zip" -C "$temp"; fi
  test -f "$vpl_src/CMakeLists.txt"
  vpl_build="$temp/libvpl-build"
  rm -rf "$vpl_build"
  cmake -G "$generator" -S "$vpl_src" -B "$vpl_build" "${compiler_args[@]}" \
    -DCMAKE_BUILD_TYPE=Release \
    -DCMAKE_MSVC_RUNTIME_LIBRARY=MultiThreaded -DUSE_MSVC_STATIC_RUNTIME=ON \
    "-DCMAKE_C_FLAGS_RELEASE=-MT -O2 -Ob2 -DNDEBUG" \
    "-DCMAKE_CXX_FLAGS_RELEASE=-MT -O2 -Ob2 -DNDEBUG" \
    -DBUILD_SHARED_LIBS=OFF -DBUILD_TESTS=OFF \
    "-DCMAKE_INSTALL_PREFIX=$(cygpath -am "$(cygpath -u "$build_root")/vpl-install")" \
    -DCMAKE_INSTALL_LIBDIR=lib >> "$log" 2>&1
  cmake --build "$vpl_build" --parallel "${OR_BUILD_JOBS:-4}" >> "$log" 2>&1
  cmake --install "$vpl_build" >> "$log" 2>&1
  vpl_u="$(cygpath -u "$build_root")/vpl-install"
  test -f "$vpl_u/lib/vpl.lib"
  test -f "$vpl_u/include/vpl/mfxvideo.h"
  test -f "$vpl_u/lib/pkgconfig/vpl.pc"
  # The static dispatcher reads the driver store through the Windows registry
  # and converts CLSIDs (advapi32!Reg*, ole32!StringFromGUID2); FFmpeg's
  # pkg-config link probe must see those system libraries beside `-lvpl`.
  sed -i 's|^Libs: .*|Libs: -L${libdir} -lvpl -ladvapi32 -lole32|' "$vpl_u/lib/pkgconfig/vpl.pc"
  grep -q -- '-ladvapi32' "$vpl_u/lib/pkgconfig/vpl.pc"
  record_env "OR_VPL_PREFIX=$vpl_prefix"
fi

# ---- SVT-AV1 (static) ------------------------------------------------------
if [[ "${OR_GPU_CODECS_ONLY_VPL:-0}" != "1" ]]; then
  svt_zip="$temp/svt-av1-$svt_version.zip"
  fetch "$svt_url" "$svt_zip" "$svt_sha256"
  svt_src="$temp/SVT-AV1-$svt_version"
  if [[ ! -d "$svt_src" ]]; then "$unzip_cmd" -xf "$svt_zip" -C "$temp"; fi
  test -f "$svt_src/CMakeLists.txt"
  svt_build="$temp/svt-av1-build"
  rm -rf "$svt_build"
  cmake -G "$generator" -S "$svt_src" -B "$svt_build" "${compiler_args[@]}" \
    -DCMAKE_BUILD_TYPE=Release \
    -DCMAKE_MSVC_RUNTIME_LIBRARY=MultiThreaded \
    "-DCMAKE_C_FLAGS_RELEASE=-MT -O2 -Ob2 -DNDEBUG" \
    "-DCMAKE_CXX_FLAGS_RELEASE=-MT -O2 -Ob2 -DNDEBUG" \
    -DBUILD_SHARED_LIBS=OFF -DBUILD_TESTING=OFF -DBUILD_APPS=OFF \
    "-DCMAKE_INSTALL_PREFIX=$(cygpath -am "$(cygpath -u "$build_root")/svt-av1-install")" \
    -DCMAKE_INSTALL_LIBDIR=lib >> "$log" 2>&1
  cmake --build "$svt_build" --parallel "${OR_BUILD_JOBS:-4}" >> "$log" 2>&1
  cmake --install "$svt_build" >> "$log" 2>&1
  svt_u="$(cygpath -u "$build_root")/svt-av1-install"
  # MSVC CMake names the static archive libSvtAv1Enc.a on this project; link.exe
  # only finds `SvtAv1Enc.lib` for `-lSvtAv1Enc`, so expose that name as well.
  if [[ -f "$svt_u/lib/libSvtAv1Enc.a" && ! -f "$svt_u/lib/SvtAv1Enc.lib" ]]; then
    cp "$svt_u/lib/libSvtAv1Enc.a" "$svt_u/lib/SvtAv1Enc.lib"
  fi
  test -f "$svt_u/lib/SvtAv1Enc.lib"
  test -f "$svt_u/lib/pkgconfig/SvtAv1Enc.pc"
  record_env "OR_SVT_AV1_PREFIX=$svt_prefix"
fi

# ---- AMD AMF headers (headers only; no AMF library) ------------------------
if [[ "${OR_GPU_CODECS_ONLY_VPL:-0}" != "1" && "${OR_GPU_CODECS_ONLY_SVT:-0}" != "1" ]]; then
  amf_src=""
  for candidate in "/clang64/include/AMF" "/mingw64/include/AMF" "/ucrt64/include/AMF"; do
    if [[ -f "$candidate/core/Version.h" ]]; then amf_src="$candidate"; break; fi
  done
  if [[ -z "$amf_src" ]]; then
    echo "AMF headers not found; install the MSYS2 package mingw-w64-clang-x86_64-amf-headers" >&2
    exit 2
  fi
  amf_u="$(cygpath -u "$build_root")/amf-include"
  rm -rf "$amf_u"
  mkdir -p "$amf_u"
  cp -R "$amf_src" "$amf_u/AMF"
  test -f "$amf_u/AMF/core/Version.h"
  record_env "OR_AMF_INCLUDE_DIR=$amf_include"
fi

echo "Windows GPU codec dependencies built:"
cat "$temp/gpu-codecs-env.txt"
