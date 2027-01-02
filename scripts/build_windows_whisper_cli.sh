#!/usr/bin/env bash
# Build the bundled whisper-cli.exe for the Windows (LGPL) package with GPU
# acceleration through Vulkan and a safe CPU fallback.
#
# Why this exists: the upstream b5454 Windows archive is a CPU-only build. The
# DMG ships a Metal whisper-cli built from source (scripts/build_macos_whisper_cli.sh);
# this is the Windows counterpart, built from the pinned whisper.cpp v1.9.4
# source with MSVC in MSYS2 (CLANG64) bash after vcvars64.bat.
#
# Vulkan, not CUDA: one binary covers Intel / AMD / NVIDIA GPUs. The build is
# configured so no machine can fail to start:
#   - BUILD_SHARED_LIBS=ON + GGML_BACKEND_DL=ON: ggml backends (ggml-vulkan.dll,
#     per-arch ggml-cpu-*.dll) are LOADED AT RUNTIME, never linked into
#     whisper-cli.exe. A machine without vulkan-1.dll, with an old driver or a
#     TDR simply has no Vulkan backend and whisper-cli falls back to the CPU
#     backend instead of failing with STATUS_DLL_NOT_FOUND.
#   - GGML_CPU_ALL_VARIANTS=ON + GGML_NATIVE=OFF: several CPU backend DLLs
#     (baseline, avx2, avx512, ...) are built and chosen by the ggml loader at
#     run time, so a CPU older than the build host never hits
#     STATUS_ILLEGAL_INSTRUCTION.
#   - GGML_VULKAN=ON: ggml-vulkan.dll links vulkan-1.dll (the OS loader); the
#     backend DLL is only loaded when whisper-cli runs.
#
# Usage: scripts/build_windows_whisper_cli.sh <whisper.cpp-src> <output-dir>
# Env:   OR_WHISPER_SRC (alternative to arg 1), OR_WHISPER_OUT_DIR (arg 2),
#        VULKAN_SDK (for glslc; auto-detected from C:\VulkanSDK\* if unset),
#        OR_BUILD_JOBS (default 4)
set -euo pipefail

src="${1:-${OR_WHISPER_SRC:-}}"
out="${2:-${OR_WHISPER_OUT_DIR:-}}"
if [[ -z "$src" || ! -f "$src/CMakeLists.txt" ]]; then
  echo "error: pass the whisper.cpp source directory (v1.9.4) as the first argument." >&2
  exit 2
fi
if [[ -z "$out" ]]; then
  echo "error: pass the output directory for whisper-cli.exe + its backend DLLs." >&2
  exit 2
fi
if [[ -z "${VULKAN_SDK:-}" ]]; then
  for candidate in /c/VulkanSDK/*; do
    if [[ -d "$candidate/Bin" && -f "$candidate/Bin/glslc.exe" ]]; then
      VULKAN_SDK="$(cygpath -w "$candidate")"
      break
    fi
  done
fi
if [[ -z "${VULKAN_SDK:-}" || ! -f "$(cygpath -u "$VULKAN_SDK")/Bin/glslc.exe" ]]; then
  echo "error: Vulkan SDK (glslc.exe) not found; set VULKAN_SDK" >&2
  exit 2
fi
export VULKAN_SDK
if ! command -v cmake >/dev/null 2>&1; then
  echo "error: cmake must be on PATH" >&2
  exit 2
fi
generator="Visual Studio 17 2022"
compiler_args=()
if command -v ninja >/dev/null 2>&1; then
  generator="Ninja"
  compiler_args=(-DCMAKE_C_COMPILER=cl.exe -DCMAKE_CXX_COMPILER=cl.exe)
fi

build="$(mktemp -d "${TMPDIR:-/tmp}/or-whisper-win-build.XXXXXX")"
trap 'rm -rf "$build"' EXIT

cmake -G "$generator" -S "$src" -B "$build" "${compiler_args[@]}" \
  -DCMAKE_BUILD_TYPE=Release \
  -DCMAKE_MSVC_RUNTIME_LIBRARY=MultiThreaded \
  "-DCMAKE_C_FLAGS_RELEASE=-MT -O2 /DNDEBUG" \
  "-DCMAKE_CXX_FLAGS_RELEASE=-MT -O2 /DNDEBUG" \
  -DWHISPER_BUILD_EXAMPLES=ON \
  -DWHISPER_BUILD_TESTS=OFF \
  -DWHISPER_BUILD_SERVER=OFF \
  -DBUILD_SHARED_LIBS=ON \
  -DGGML_BACKEND_DL=ON \
  -DGGML_CPU_ALL_VARIANTS=ON \
  -DGGML_NATIVE=OFF \
  -DGGML_VULKAN=ON > "$build/configure.log" 2>&1 || {
    tail -30 "$build/configure.log" >&2
    exit 1
  }
cmake --build "$build" --config Release --parallel "${OR_BUILD_JOBS:-4}" \
  > "$build/build.log" 2>&1 || {
    tail -40 "$build/build.log" >&2
    exit 1
  }

# Collect the executable and every backend DLL. The layout the app expects is
# flat beside whisper-cli.exe (stage_windows_bundle.ps1 copies the directory).
mkdir -p "$(cygpath -u "$out")"
exe="$(find "$build" -name whisper-cli.exe -print -quit)"
[[ -n "$exe" && -f "$exe" ]] || { echo "error: whisper-cli.exe was not produced" >&2; exit 1; }
cp "$exe" "$(cygpath -u "$out")/whisper-cli.exe"
dlls="$(find "$build" -maxdepth 4 -name 'ggml*.dll' -o -name 'whisper.dll' | sort -u)"
count=0
while IFS= read -r dll; do
  [[ -n "$dll" ]] || continue
  cp "$dll" "$(cygpath -u "$out")/"
  count=$((count + 1))
done <<< "$dlls"
if [[ "$count" -eq 0 ]]; then
  echo "error: no ggml backend DLLs were produced (GGML_BACKEND_DL did not take effect)" >&2
  exit 1
fi
# ggml-vulkan.dll is the GPU backend; its absence means a CPU-only build.
if ! find "$(cygpath -u "$out")" -maxdepth 1 -name 'ggml-vulkan.dll' | grep -q .; then
  echo "error: ggml-vulkan.dll was not produced (Vulkan disabled?)" >&2
  exit 1
fi
# The CLI must not link vulkan-1.dll directly: with GGML_BACKEND_DL the Vulkan
# backend is a runtime-loaded DLL, so a machine without vulkan-1.dll still
# starts on the CPU backend.
if command -v objdump >/dev/null 2>&1; then
  if objdump -p "$(cygpath -u "$out")/whisper-cli.exe" | grep -qi 'vulkan-1\.dll'; then
    echo "error: whisper-cli.exe links vulkan-1.dll directly; the Vulkan backend must be runtime-loaded" >&2
    exit 1
  fi
fi
echo "staged whisper-cli.exe (+$count backend DLLs) in $out"
