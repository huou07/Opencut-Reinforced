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

# The runtime's own build names its output after the toolchain that produced it: Unix
# archives are `lib<name>.a`, an MSVC build writes `<name>.lib`. Which one is present is
# also which COMPILER this recipe must use — an MSVC archive is COFF and clang cannot link
# it without a compatible toolchain, so the archive decides rather than `uname`.
if [[ -f "$RIVE_RUNTIME_OUT/librive.a" ]]; then
  rive_lib() { echo "$RIVE_RUNTIME_OUT/lib$1.a"; }
  toolchain="unix"
elif [[ -f "$RIVE_RUNTIME_OUT/rive.lib" ]]; then
  rive_lib() { echo "$RIVE_RUNTIME_OUT/$1.lib"; }
  toolchain="msvc"
else
  echo "no runtime libraries under $RIVE_RUNTIME_OUT" >&2
  echo "build them first:  cd \"$RIVE_RUNTIME_SRC/tests\" && ../build/build_rive.sh release" >&2
  exit 2
fi

mkdir -p "$OR_RIVE_OUT"
if [[ "$toolchain" = "msvc" ]]; then
  # An MSVC build writes COFF objects, so the companion must be compiled by the same
  # family. `cl` is expected on PATH, which is what the product's own setup command
  # arranges by calling vcvars64.bat first.
  cxx="${CXX:-cl}"
  # `cl` is on PATH only inside a Visual Studio developer environment, and the panel's
  # setup button is pressed by a person who has never opened one. Rather than refuse with
  # "find vcvars64 yourself", this script RE-EXECUTES ITSELF inside that environment: a
  # two-line batch file calls the initialiser and then this same script again, with
  # `OR_RIVE_ENV_READY=1` so the second run does not loop.
  #
  # Reading `vcvars64.bat`'s effect back into bash was tried first and abandoned. Every
  # form of `call "C:\Program Files (x86)\..."` passed through Git's bash and `cmd /c`
  # in one string loses a quote (`'\"C:\Program Files (x86)\"' is not recognized`), and
  # the version that did survive produced a PATH that stopped being a bash PATH
  # (`rm: command not found`). A batch file has no quoting to lose, and cmd can run the
  # compiler without bash ever holding its environment.
  if ! command -v "$cxx" >/dev/null 2>&1; then
    if [[ "${OR_RIVE_ENV_READY:-}" = "1" ]]; then
      echo "still no C++ compiler after importing the Visual Studio environment." >&2
      exit 5
    fi
    vswhere="/c/Program Files (x86)/Microsoft Visual Studio/Installer/vswhere.exe"
    vcvars=""
    if [[ -x "$vswhere" ]]; then
      vs_root="$("$vswhere" -latest -products '*' -property installationPath 2>/dev/null | tr -d '\r')"
      if [[ -n "$vs_root" ]]; then
        candidate="$(cygpath -u "$vs_root")/VC/Auxiliary/Build/vcvars64.bat"
        [[ -f "$candidate" ]] && vcvars="$candidate"
      fi
    fi
    if [[ -z "$vcvars" ]]; then
      echo "no C++ compiler: cl is not on PATH and Visual Studio was not found." >&2
      echo "install Visual Studio Build Tools with the C++ workload, or run this from a" >&2
      echo "Developer Command Prompt where cl is already on PATH." >&2
      exit 5
    fi
    echo "importing the Visual Studio environment from $(cygpath -w "$vcvars")"
    # `cygpath -m` writes a WINDOWS path with FORWARD slashes. A backslash path inside a
    # `bash -c "..."` string is read by bash, not by Windows, so `C:\Users\hp\rsrc`
    # arrived as `C:Usershprsrc` — the backslashes were escape characters for the shell it
    # was being handed to. Forward slashes mean the same thing to cmd and need no escaping.
    here_win="$(cygpath -m "$here")"
    self_win="$(cygpath -m "${BASH_SOURCE[0]}")"
    # The inner command is quoted ONCE, for cmd, and the variables this recipe needs are
    # passed through `set` so the re-executed script sees exactly the environment the
    # person's shell had.
    runner="$(mktemp)"; runner="$runner.bat"
    {
      printf '@echo off\r\n'
      printf 'call "%s" >nul 2>&1\r\n' "$(cygpath -w "$vcvars")"
      printf 'set OR_RIVE_ENV_READY=1\r\n'
      printf 'set RIVE_RUNTIME_SRC=%s\r\n' "$(cygpath -m "$RIVE_RUNTIME_SRC")"
      printf 'set RIVE_RUNTIME_OUT=%s\r\n' "$(cygpath -m "$RIVE_RUNTIME_OUT")"
      printf 'set OR_RIVE_OUT=%s\r\n' "$(cygpath -m "$OR_RIVE_OUT")"
      printf '"C:\\Program Files\\Git\\bin\\bash.exe" -c "cd \"%s\" && bash \"%s\""\r\n' \
        "$here_win" "$self_win"
    } > "$runner"
    # `exit` with the batch file's own code, so a failed compile is still a failed setup.
    cmd //c "$(cygpath -w "$runner")"
    status=$?
    rm -f "$runner"
    exit $status
  fi
  # `-flto` and the GNU-style flags below are clang's; MSVC spells the same intent
  # differently and its release build needs none of the LTO juggling, because its
  # objects are ordinary COFF rather than LLVM bitcode.
  lto=()
else
  cxx="${CXX:-clang++}"
  # -flto is not an optimisation here: the runtime's release objects are LLVM
  # bitcode, so a link without it cannot read them at all.
  lto=(-flto)
fi
platform_libs=()
# These are not preferences: they are the macros the runtime's own build defines,
# read out of `tests/out/release/rive.make` (`DEFINES +=`). A feature macro that
# changes a class layout and is defined on one side only is an ODR violation, and
# its symptom is a `std::bad_alloc` deep inside an artboard rather than a link
# error — so they are copied from the build that produced the archives.
tag_defs=("-DOR_RIVE_RUNTIME_TAG=\"$RIVE_RUNTIME_TAG\""
          "-DOR_RIVE_RUNTIME_VERSION=\"${RIVE_RUNTIME_TAG#runtime-v}\"")
if [[ "$toolchain" = "msvc" ]]; then
  # An MSVC build of the runtime is configured from its own `PreprocessorDefinitions`,
  # read out of `tests/out/release/rive.vcxproj`, and the list is NOT the Unix one:
  # `RIVE_WINDOWS` and the two `ORE_BACKEND_D3D*` backends are only defined there, while
  # `RIVE_DESKTOP_GL` is defined by BOTH. Compiling with the Unix set instead reaches
  # MSVC's `<atomic>` with a class layout the archives were not built with and fails with
  # `error C4430: missing type specifier` followed by `error C1003: error count exceeds
  # 100` — the same ODR violation the comment above describes, one platform over.
  feature_defs=(-DWITH_RIVE_TOOLS -DWITH_RIVE_TEXT -DRIVE_CANVAS -DWITH_RIVE_LAYOUT
                -DRELEASE -DNDEBUG -DNOMINMAX -D_CRT_SECURE_NO_WARNINGS
                -D_SILENCE_CXX20_IS_POD_DEPRECATION_WARNING
                -D_SILENCE_ALL_CXX20_DEPRECATION_WARNINGS
                -DRIVE_WINDOWS -DRIVE_DESKTOP_GL -DORE_BACKEND_GL
                -DORE_BACKEND_D3D11 -DORE_BACKEND_D3D12 -DRIVE_ORE -DYOGA_EXPORT=
                -D_RIVE_INTERNAL_ -D_USE_MATH_DEFINES -D_HAS_EXCEPTIONS=0
                "${tag_defs[@]}")
else
  feature_defs=(-DWITH_RIVE_TOOLS -DWITH_RIVE_TEXT -DRIVE_CANVAS -DWITH_RIVE_LAYOUT
                -DRIVE_DESKTOP_GL -DORE_BACKEND_GL -DRIVE_ORE -DYOGA_EXPORT=
                -D_RIVE_INTERNAL_ -DRELEASE -DNDEBUG
                "${tag_defs[@]}")
fi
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
    if [[ "$toolchain" = "msvc" ]]; then
      # The .lib names below are resolved by `cl` itself, so they are spelled the way a
      # person would on a command line rather than as `-l` flags.
      platform_libs=(opengl32.lib gdi32.lib user32.lib)
      # RIVE_WINDOWS is already in the MSVC feature set, read from the runtime's own
      # project file; adding it twice is harmless but adding only DRIVE_WINDOWS would
      # leave the Windows-specific head of the runtime's surface disabled.
      platform_defs=()
    else
      platform_libs=(-lopengl32 -lgdi32 -luser32)
      platform_defs=(-DRIVE_WINDOWS)
    fi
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

includes=(-I"$RIVE_RUNTIME_SRC/include"
          -I"$RIVE_RUNTIME_SRC/renderer/include"
          -I"$RIVE_RUNTIME_SRC/renderer/glad"
          -I"$RIVE_RUNTIME_SRC/renderer/glad/include")
archives=("$(rive_lib rive)" "$(rive_lib rive_pls_renderer)" "$(rive_lib rive_decoders)"
          "$(rive_lib rive_yoga)" "$(rive_lib rive_harfbuzz)" "$(rive_lib rive_sheenbidi)"
          "$(rive_lib libpng)" "$(rive_lib libwebp)" "$(rive_lib libjpeg)" "$(rive_lib zlib)")

if [[ "$toolchain" = "msvc" ]]; then
  # MSVC takes `/`-prefixed options and no `=` between a define and its value. The
  # defines that carry a string need their quotes escaped for the command line, which
  # `cl` passes through to the compiler.
  # `-` rather than `/` for every option: `cl` accepts both, and Git's bash rewrites an
  # argument that starts with `/` into a Windows path before `cl` ever sees it — the
  # first attempt produced `unrecognized source file type '…/Git/nologo'`.
  msvc_defs=()
  for define in "${feature_defs[@]}" "${platform_defs[@]}"; do
    # `cl` needs `/D` (or `-D`) IN FRONT of the name; stripping it produced
    # `-WITH_RIVE_TOOLS`, which `cl` read as a numeric argument.
    msvc_defs+=("-D${define#-D}")
  done
  msvc_includes=()
  for include in "${includes[@]}"; do
    # An MSVC invocation needs a WINDOWS path: `/c/Users/...` means nothing to `cl`, and
    # Git's bash does not rewrite it when it follows a `-I`. `cygpath` is what translates,
    # and it is present exactly where this branch runs.
    msvc_includes+=("-I$(cygpath -w "${include#-I}")")
  done
    # `-MT` not `-MD`: the runtime's release build defines `RuntimeLibrary=MultiThreaded`
  # (static CRT), and a companion compiled `-MD` links the DLL CRT instead. The two CRT
  # dialects cannot share a link — MSVC reports it as 874 copies of `error LNK2038:
  # mismatch detected for 'RuntimeLibrary'].
  "${cxx[@]}" -nologo -std:c++17 -O2 -EHsc -MT \
    "${msvc_defs[@]}" "${msvc_includes[@]}" \
    "${sources[@]}" \
    "${archives[@]}" "${platform_libs[@]}" \
    "-Fe:$(cygpath -w "$OR_RIVE_OUT")\\rive-render.exe"
else
  "$cxx" -std=c++17 -O2 "${lto[@]}" "${feature_defs[@]}" "${platform_defs[@]}" \
    "${sources[@]}" \
    "${includes[@]}" \
    "${archives[@]}" \
    "${platform_libs[@]}" \
    -o "$OR_RIVE_OUT/rive-render"
fi

echo "built $OR_RIVE_OUT/rive-render against $RIVE_RUNTIME_TAG"
