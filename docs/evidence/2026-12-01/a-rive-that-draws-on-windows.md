# A Rive that draws on Windows

**Date:** 2026-12-01
**Row:** matrix "Rive" — the owner's condition that the workflow be tested on macOS,
Linux AND Windows.

## What was believed, and what was true

The row said Windows "has not been built", and named the reason: the C++ toolchain was not
found on that host. Both halves were wrong in different ways.

The toolchain WAS installed — Visual Studio 2022 BuildTools with MSVC 14.44, plus the
Windows SDK and `fxc.exe` — and nothing was on `PATH`. That is not the same claim, and the
difference is a person pressing a setup button and being told nothing is installed.

The second half was worse: the runtime's own build does not use MSVC even when it is there.
Its default toolset is `clang`, and asking for that produces

```
error MSB8020: The build tools for ClangCL (Platform Toolset = 'ClangCL') cannot be found
```

for every one of the twelve projects. `--toolset=msc` is a real premake option and is what
the runtime itself documents; the row had been reading a missing COMPONENT as a missing
toolchain.

## The four platform facts, none of them guesses

1. **`wglGetProcAddress` is only half a lookup.** It answers NULL for every function
   OpenGL 1.1 exports, because those live in `opengl32.dll` rather than in the driver's
   extension mechanism. glad does not test the pointer before calling it, so the helper
   died with `exit=-1073741819` (an access violation) before the first frame. The fix is
   the documented second half: `GetProcAddress` on the already-loaded module, with the
   driver's own non-NULL sentinels (1, 2, 3, −1) rejected first.

2. **The MSVC build's macro set is not the Unix one.** Read out of the generated
   `rive.vcxproj`, it carries `RIVE_WINDOWS`, `RIVE_DESKTOP_GL`, `ORE_BACKEND_D3D11`,
   `ORE_BACKEND_D3D12`, `NOMINMAX`, `_USE_MATH_DEFINES` and `_HAS_EXCEPTIONS=0`. Compiling
   with the Unix set reaches MSVC's `<atomic>` with a class layout the archives were not
   built with and fails as `error C4430: missing type specifier` and then
   `error C1003: error count exceeds 100` — an ODR violation, which is the failure mode
   R14a already names for a macro defined on one side only.

3. **The C runtime must match.** The runtime's release configuration is
   `RuntimeLibrary=MultiThreaded`, so a companion compiled `-MD` links the DLL CRT against
   archives built for the static one and the link reports it 874 times:
   `error LNK2038: mismatch detected for 'RuntimeLibrary'`.

4. **`_stat` is not `stat`.** MSVC's own header declares `_stat64i32` beside the POSIX name
   and they are unrelated types: `error C2664: cannot convert argument 2 from 'stat *' to
   '_stat64i32 *'`.

## The recipe had to stop requiring a prepared shell

`cl` is on `PATH` only inside a Visual Studio developer environment, and the panel's setup
button is pressed by somebody who has never opened one. Four attempts were made to import
that environment into bash and all four failed for the same reason — a path containing a
space cannot survive being quoted through Git's bash into `cmd`:

- `cmd //c "call \"C:\Program Files (x86)\…\vcvars64.bat\" && set"` →
  `'\"C:\Program Files (x86)\…\"' is not recognized as an internal or external command`;
- `cmd /s //c "…"` → the same;
- a batch file whose `set` was redirected → the redirection was swallowed;
- the version that DID read the variables replaced bash's `PATH` with a Windows one and
  produced `rm: command not found` a few lines later.

The recipe now writes a throwaway batch file that calls the initialiser and then runs THIS
SAME SCRIPT again with `OR_RIVE_ENV_READY=1`. A batch file has no quoting to lose, and the
second run has the environment the panel could not create. Paths handed to that file are
written by `cygpath -m`, because `cygpath -w`'s backslashes are escape characters for the
bash the file is handed to — `C:\Users\hp\rsrc` arrived as `C:Usershprsrc`.

## Verified by rendering, not by linking

```
rive-render 0.1.830 (rive-runtime runtime-v0.1.830) options: describe artboard state-machine animation
drawing through opengl
drawing state machine State Machine 1
wrote 6 frame(s) at 128x96 into C:\Users\hp\rvframes
```

| frame | md5 | opaque pixels | distinct colours |
|---|---|---|---|
| 0 | `1431565f…` | — | — |
| 1 | `6583cca6…` | 9 216 | 77 |
| 2 | `3afb08fb…` | — | — |
| 3 | `71930acf…` | — | — |
| 4 | `99582fc5…` | — | — |
| 5 | `0b2c63ca…` | — | — |

Six frames, six md5s, and the same run repeated gives the same six hashes — the render is
deterministic. Linux reports 9 216 opaque pixels and 80 distinct colours for the same
artboard, so the two backends agree on the geometry exactly and differ only in how they
dither a gradient, which is what R14a's per-frame rule asks for and no more.

## What this does NOT claim

- No byte-identical comparison between the two backends. They draw the same artboard; the
  gradient dithering is the platform's.
- No `or tools start rive` end-to-end on Windows. The host's `or.exe` is version 0.1.4 and
  predates the whole companion catalog, so the product verb was not driven there; the helper
  it would launch is what was built and measured.
- The MotionScene Rive node is still absent, which is the row's other stated gap and stays
  PARTIAL for that reason.
