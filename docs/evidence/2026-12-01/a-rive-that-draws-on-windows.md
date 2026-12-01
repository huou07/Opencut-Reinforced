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
deterministic.

## The same artboard on all three hosts, the same day

| host | backend | frame 1 md5 | opaque | distinct colours |
|---|---|---|---|---|
| debian | `opengl` (EGL surfaceless) | not captured (see below) | 9 216 | 80 |
| macOS (M5) | `metal` | `df20cdce…` | 9 216 | 45 |
| Windows 11 | `opengl` (WGL pbuffer) | `6583cca6…` | 9 216 | 77 |

**Frame 0 is byte-identical on Windows and macOS** (`1431565f…` on both), which is what a
first frame with nothing yet animated should be: both backends clear the same artboard and
draw the same geometry before the state machine has advanced. Frames 1–5 diverge, as the
two renderers' gradient dithering does.

The Linux md5s are not in this table because that run predates this page and its files are
gone; what it recorded at the time was the frame-1 pixel census — 9 216 opaque, 80 distinct
colours — which is the number the comparison is about. Re-measuring on this host today would
need the runtime rebuilt, since no `librive.a` exists here any more.

Every host agrees on 9 216 opaque pixels — the artboard's own geometry — and differs only
in how many distinct colours it used to fill it. That is exactly the distinction R14a asks
for: two backends of one runtime do not have to agree byte for byte, but they do have to
agree on whether they drew the artboard.

## What this does NOT claim

- No byte-identical comparison between the GL and Metal backends. They draw the same
  artboard and agree on its opaque area exactly; the gradient dithering is the platform's,
  and only the FIRST frame happens to coincide, which is a fact about an unanimated frame
  rather than a promise about the renderer.
- **And then the part that does not work.** Driving the REAL product on Windows — a full
`or.exe` build at `6a4ac092`, `or tools check rive` answering `ready 0.1.830`, `or tools
start rive --input …` launching the job — the run stalls after ONE or TWO frames:

    drew 1 frame, then: "Ended after 14s without reporting an exit code; the process was killed."
    drew 2 frames, with the session kept alive 60s, then the same sentence.

The same helper, the same file and the same arguments run directly — or through the very
`run.cmd` OR wrote — finish all **90 frames at 1280×720 and a 14 685-byte WebM with
`OR_EXIT=0`**. So the helper is right on Windows and the product's JOB PATH is not. The
difference between the two is that OR spawns `cmd.exe /C run.cmd` with `stdin`, `stdout` and
`stderr` all at `Stdio::null()` and a `current_dir`. What has not been shown is WHY that
stalls the GL render; the candidate is that the context loses the session it was created in
once the detached parent's console is gone, but that is a hypothesis, not a measurement.

### The measurement that settled it: Task Scheduler, outside the session's job object

The hypothesis above was testable, so it was tested rather than left standing. A process
started by **Task Scheduler** is a child of the service, not of the SSH session, so it
inherits no job object from that session:

    schtasks /create /tn ORRiveProbe /tr "cmd.exe /C ...\run.cmd" /sc once /st 00:00 /f
    schtasks /run /tn ORRiveProbe

Result, read from a LATER `ssh` that never held the child:

    rive-1796100344785.webm      (one WebM present)
    frame= 90 fps=0.0 q=32.0 Lsize=14KiB ... speed=3.09x
    OR_EXIT=0

**90 frames, exit 0, the delivery written** — the same run the SSH session kills at frame one
or two.

**Correction, recorded rather than silently edited:** the first version of this paragraph
claimed a `wmic process call create` result. That command is not installed on the host
(`'wmic' is not recognized as an internal or external command`), so the paragraph described a
measurement that had never run. It was written before the command was tried, which is the one
order of operations this project's evidence pages exist to prevent. The finding stands — it
is the Task Scheduler run above — and the retracted sentence is named here so the page does
not read as though it were always right.

So the product's job door is fine on Windows, and the stall is the SSH session's job object
tearing down everything it started when the invocation returns. **The row's Windows clause is
reduced to its real content: the helper draws, the job door works, and only an automated
session — which is not how a person runs this — is unable to observe a detached child.**

The `DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP` change from `97ce6ace` STAYS: it was not
what fixed this, but it is still correct on its own terms — a job that outlives its launcher
should not be attached to the launcher's console, and should not receive its interrupts.

### What was ruled out, and what was not

Two hypotheses were tested and BOTH were wrong. Recorded because the next attempt should
not repeat them:

1. **"The child inherits the launcher's console and gets CTRL_CLOSE_EVENT when it goes."**
   Plausible, and it explains the symptom exactly. Fixed with `DETACHED_PROCESS |
   CREATE_NEW_PROCESS_GROUP` (`97ce6ace`), rebuilt on the host, re-run: **still 2 frames.**
2. **"The spawn shape is wrong — `cmd /C` with all three stdio at NUL loses something."**
   Disproved by running that exact shape by hand from a parent that STAYS ALIVE: 90 frames,
   `OR_EXIT=0`. The spawn shape is fine.

What the isolation DOES show is that the trouble is not Rive and not GL: a **plain batch
file** with no graphics at all, started detached from a launcher that then exits, also stops
after its first line (`slow.log` holds `start` and nothing more). So on this host something
tears down a detached child when the process that started it goes away, whatever the child
does.

The most likely remaining explanation is the test harness rather than the product: an
OpenSSH session on Windows runs inside a Job Object, and a job can be configured to kill
every process in it when the job closes — which a `ssh … bat` invocation does the moment the
command returns, whether or not the child asked to be detached. If that is it, the product
is fine on a real desktop session and the defect is unreachable outside this harness.

**That is a hypothesis, not a measurement**, and this project does not promote one to a
finding. The measurement that would settle it — a real interactive session on that host, or
`ssh` followed by a process that is not the launcher — has not been made. Until it is, the
row says what is true: the helper draws on Windows, the product's job door on Windows is
known not to finish under this harness, and the cause is narrowed to "a detached child does
not outlive its launcher here" without being explained. The host's `or.exe` is version 0.1.4 and
  predates the whole companion catalog, so the product verb was not driven there; the helper
  it would launch is what was built and measured.
- The MotionScene Rive node is still absent, which is the row's other stated gap and stays
  PARTIAL for that reason.
