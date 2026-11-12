# The packaged FFmpeg had every SIMD path compiled out (2026-11-12)

Last reviewed: 2026-11-12

Scope: what `--disable-asm` actually does to an FFmpeg build, the first-party
same-version A/B on macOS arm64 that priced it, the recipe and verification
changes that removed it, and the residual rows on each host.

This is one campaign page of the export and render performance reference. The
methods, the hosts, the current ceilings and the reading order are in
[export-performance.md](../export-performance.md).

## 2026-11-12 — the packaged FFmpeg had every SIMD path compiled out

Last reviewed: 2026-11-12

Revision `b810f905` plus the recipe change described below. Host: macOS M5, the
real fixture `/tmp/or-bench/bench1080.mp4` (1920×1080, 30 fps, 360 frames,
SHA-256 `877f78da…`), 300 frames per run.

### What the flag actually did

The build looked like "assembly off, C fallback on". It was worse. FFmpeg's
`configure:8193` reads:

```sh
enabled asm || { arch=c; disable $ARCH_LIST $ARCH_EXT_LIST; }
```

`--disable-asm` therefore forces `arch=c` and disables the entire architecture
extension list. In the shipped prefix's own `config.h`:

```
ARCH_AARCH64 0   ARCH_X86_64 0   HAVE_NEON 0   HAVE_ARMV8 0
HAVE_DOTPROD 0   HAVE_I8MM 0     HAVE_INLINE_ASM 1
```

So on Apple silicon the packaged build had **no NEON at all** — the vectorised
C intrinsics paths were compiled out along with the hand-written `.s` files.
`HAVE_INLINE_ASM 1` is the only survivor, which is why the build still linked
and still passed every correctness test: it was correct and roughly half speed.

The same is true of the Debian prefix (`~/or-build/ffmpeg-8.1.3/config.h`,
identical zeros), and of Windows by the same recipe.

### Why the earlier rejection was wrong

[rejected-experiments.md](rejected-experiments.md) recorded a 2026-10-27 probe
where an asm build "decoded 310.9 vs 308.8 fps, yuv420p→BGRA within noise" and
concluded the cost was memory traffic rather than missing SIMD. That probe was
taken on a different host, with FFmpeg 9.0.1, and it measured the *decode to
BGRA* and *YUV→RGB* directions. It does not generalise:

- The direction that matters for the VP9 writer is **RGBA→YUV420P**, and that
  path is where the SIMD lives in current FFmpeg.
- Both prefixes here are the pinned 8.1.3, so version drift cannot explain the
  gap.

The rejection stands for the two directions it actually measured. It is
superseded for the conversion direction, which is why this page exists.

### The A/B

Same release binary (`target/release/deps/or_app_bridge-cdfcac6acc1d71f7`), same
fixture, `DYLD_FALLBACK_LIBRARY_PATH` switched between the shipped prefix and an
otherwise-identical asm-enabled prefix built from the pinned tarball with the
same argument list minus `--disable-asm`. Rows are seconds, 5 runs each,
interleaved, machine otherwise idle; the encode rows run synthesised frames so
they isolate the writer from render and decode.

| Row | shipped (`arch=c`) | asm | ratio |
|---|---|---|---|
| encode-only webm, 300 f | 2.490 median (2.308–2.531) | **1.567** median (1.558–1.628) | **1.59×** |
| encode-only mkv/FFV1, 300 f | 1.246 median | 1.216 median | 1.02× |
| encode-only mp4 (NV12 path), 300 f | 1.062 | 1.062 | 1.00× |
| decode to RGBA, 300 f | 0.665 median | **0.292** median | **2.28×** |
| decode to NV12, 300 f | 0.279 median | **0.206** median | **1.35×** |

The pattern is exactly the mechanism: only the rows that pass through a swscale
colour conversion move. MP4 takes the NV12 path and never calls the scaler, so it
is unchanged to three decimals; FFV1 has no scaler either and moves only by
noise. The WebM writer is the row that pays per frame, and it pays 1.59×.

An independent CLI check agrees on direction and magnitude: `ffmpeg -benchmark
-i bench1080.mp4 -an -f matroska -y /dev/null` cost 3.71 s user time in the
shipped prefix against 2.34 s in the asm one.

Full-export rows measured at the same time are noisier than the encode-only rows
because render and decode dominate and the run drifted under host load (the WebM
full row ranged 5.85–8.35 s on both prefixes). They are not quoted as evidence
here; the encode-only and decode rows are the ones that isolate the change.

### The same A/B on Debian (x86_64)

The identical pair was rebuilt and measured on the Debian host (i5-13500T, 20
threads, load average 0.6): one prefix from `~/or-build/ffmpeg-8.1.3-install` (the
previously shipped `--disable-asm` build) and one from
`scripts/build_linux_ffmpeg.sh` at this revision (same argument groups, now
asm-enabled by default, `HAVE_X86ASM 1`, `HAVE_AVX2 1`). Same binary
(`target/release/deps/or_app_bridge-f7839a5b13481d07`), 8 runs per row, ABBA order.

| Row | shipped (`arch=c`) | asm | ratio |
|---|---|---|---|
| encode-only webm, 300 f | 4.990 median (4.953–5.028) | **2.676** median (2.634–2.707) | **1.86×** |
| encode-only mkv/FFV1, 300 f | 1.577 median | 1.365 median | 1.16× |
| encode-only mp4 (NV12 path), 300 f | 0.768 | 0.769 | 1.00× |
| decode to RGBA, 300 f | 0.633 median | **0.554** median | 1.14× |
| decode to NV12, 300 f | 0.341 median | 0.311 median | 1.10× |

The x86 writer gain is larger than on arm64 (1.86× against 1.59×) because the
shipped x86 build lost both the SSE/AVX paths and the hand-written vp9 assembly
helpers. The decode rows move less than on arm64 (1.10–1.14× against 1.35–2.28×)
because this host's software H.264 decode was already fast enough that the
conversion after it dominates less of the total.

### The re-staged cache prefix is the same build

After `scripts/stage_macos_ffmpeg.sh` rebuilt the default cache prefix from the
fixed recipe, its rows match the standalone reference prefix to within run noise
(webm encode row 1.364 s against 1.378 s, FFV1 0.899 s against 0.896 s), which is
the check that the recipe change actually reaches the prefix the app links. The
prefix now reports `ARCH_AARCH64 1 / HAVE_NEON 1 / HAVE_DOTPROD 1` and no
`--disable-asm` in its configuration string, and a second run of the stage script
short-circuits on `verify_prefix` as it should.

### The change

The flag was removed from all four places that carried it:

- `.github/workflows/platform-verification.yml` and
  `.github/workflows/desktop-release.yml` — the shared
  `FFMPEG_COMMON_CONFIGURE_ARGS` group, which the Windows and Linux recipes read
  through `scripts/ffmpeg_configure_args.py` rather than copying.
- `scripts/stage_macos_ffmpeg.sh` — its own `configure_args` array.
- `scripts/stage_android_ffmpeg.sh` — its own `common_configure_args` array.

Three things had to move with it or the fix would have been a no-op:

- **The rust CI job needed nasm.** On x86_64 `configure` probes the assembler and
  hard-fails with "nasm not found or too old". That job builds FFmpeg from source
  and had no nasm, so removing the flag alone would have broken it. It is now
  installed there. aarch64 needs no nasm at all: it uses clang's integrated
  assembler, which is why the macOS asm build above succeeded on a host with no
  nasm present.
- **The cached prefix had to stop verifying.** `stage_macos_ffmpeg.sh` short-
  circuits when an existing prefix passes `verify_prefix`, so a machine that had
  already built once would have kept its asm-less prefix forever. The check now
  rejects a configuration string containing `--disable-asm`.
- **A gate had to exist.** `scripts/verify_ffmpeg_helpers.py` already rejects
  licence options; it now also rejects `--disable-asm` with the message that the
  SIMD paths are compiled out, and `scripts/test_verify_ffmpeg_helpers.py` pins
  both the rejection and the absence of the flag from every recipe (parsing
  argument positions, so prose about the flag is allowed).

### What is left

The change is in the recipes, so it takes effect for builds made from this
revision onward. Every prefix built before it still carries the flag until
rebuilt. `scripts/stage_macos_ffmpeg.sh` now refuses to reuse such a prefix, so
the macOS stage run rebuilds it in place; `scripts/build_linux_ffmpeg.sh` and
`scripts/build_windows_ffmpeg.sh` rebuild from their own work roots each time and
pick the change up on their next run. One consequence worth stating: a machine
that re-runs a packaging lane will get a *faster* binary than the one it shipped
before, so an A/B against an older artifact is comparing two different builds, not
two versions of the code.

### Windows, measured on the third host

The Windows host came back mid-session and was measured at the same revision as
the other two, in the interactive desktop session through `schtasks /IT` — a
session-0 run over SSH is demoted by Power Throttling and reads about 25 % low, as
[the Windows profiling page](../../platforms/windows/performance/profiling.md)
records.

Encode-only, 300 synthetic 1080p frames, five interleaved rounds, ABCA/ABBA order,
`Get-Process.Modules` used to confirm which prefix each run actually loaded (the
two prefixes share DLL names, so PATH order alone would not prove it):

| Row | `arch=c` median | SIMD median | Change |
|---|---:|---:|---:|
| WebM (RGBA→YUV420P + VP9) | 30.6 fps | 57.4 fps | **1.88x** |
| MP4 (NV12, no scaler) | 273.4 fps | 277.9 fps | within noise |
| MKV/FFV1 (BGRA, no scaler) | 66.3 fps | 66.0 fps | within noise |

Whole project, 9 142 frames, alternating prefixes in one session: MP4 33.8/33.3
fps (`arch=c`) against 86.9/72.5 fps (SIMD), i.e. **2.2–2.6x**; WebM 24.6 against
31.2 (**1.27x**); MKV/FFV1 41.6 against 42.5 (within noise, encode-bound). A
forward-only pair taken earlier in the same session (40.5 against 85.9 fps for
MP4) bounds the same gap less tightly; the interleaved pair is the quoted one
because a 15 W Core 5 drifts under sustained load.

CONFOUND, stated rather than hidden: the SIMD prefix on this host is an ad-hoc
MSVC build from an earlier session, not this repository's recipe — it enables
`null`, `rawvideo`, `wrapped_avframe` and `image2` components the shared profile
does not. That extra surface cannot explain the split, because the rows that moved
are exactly the two that call the RGBA→YUV420P scaler (`WebM` and the whole-project
MP4 row, which composites 35 video and 194 text layers in RGBA) while the two rows
that never call it are unchanged within noise. A rebuild of the control prefix from
`scripts/build_windows_ffmpeg.sh` was attempted for a flag-only pair and did not
complete — `configure` failed its `opus` pkg-config link probe under MSYS2 in the
time available — so a strictly flag-only Windows A/B is **UNVERIFIED** and the
numbers above are the evidence that exists.

The 2026-11-07 note that an ad-hoc MSVC asm build aborted the export path with
`0xC0000005` did **not** reproduce: this session ran all three whole-project
profiles plus 30 encode rows on an asm-enabled Windows prefix with no crash. The
open question is therefore narrowed to that one 2026-11-07 artifact, not to asm
builds in general.

### Whole-project rows, and the control that makes them believable

The synthetic rows above isolate the conversion. The number a person compares
between builds is the whole project, so the same 9 142-frame project was exported
on both prefixes from one shell, alternating.

The first attempt at a control was built from a hand-trimmed configure list and
could not run the row at all: `export_project_benchmark` aborted with
`EXPORT_MEDIA_DECODE_FAILED: Invalid data found when processing input`, because a
reduced profile drops decoders and demuxers the project needs. A control prefix
has to be the *exact* staged profile plus `--disable-asm`; anything less fails at
runtime, not at build time. `/tmp/or-c2-install` is that prefix, and its rows
reproduce the ceiling recorded before this change, which is what earns it the
right to be called a control.

`OR_PROJECT_BENCH=$HOME/Movies/13.orproj`, 1 500-frame range, ABBA order, five
pairs, macOS M5, same release binary:

| Profile | shipped `arch=c` | this change | ratio |
|---|---:|---:|---:|
| MP4 (H.264 + AAC) | 176.0 / 177.2 / 168.1 / 170.2 / 162.4 (median 170.2) | 243.0 / 243.1 / 244.0 / 243.7 / 245.6 (median 243.4) | **1.43×** |
| WebM (VP9 + Opus) | 89.8 / 86.8 / 86.2 / 85.3 / 84.2 (median 86.2) | 93.6 / 92.3 / 91.8 / 92.1 / 90.4 (median 92.1) | 1.07× |
| MKV (FFV1 + PCM) | 155.4-161.3 | 152.1-163.7 | within noise |

The full-project MP4 row on the new prefix measured 267.5 / 267.3 / 267.4 fps
against a 171.0-175.9 fps ceiling recorded before the change. That ceiling was
not wrong: it was the asm-less build's honest number, and the control above lands
on it again.

Why MP4 gains the most on the whole project while its synthetic row is unchanged:
the synthetic MP4 row writes NV12 and never calls the scaler, but the real project
is 35 video clips plus 194 text layers, so most frames are composited in RGBA and
have to be converted before the encoder sees them. The conversion is exactly what
the flag disabled.

### Debian i5-13500T, whole project

`13-debian.orproj` (94 media entries, every source local to that host), same
release binary. Full 9 142-frame rows, one run per prefix per profile, alternating
prefixes inside one session:

| Profile | asm-less prefix | this change | ratio |
|---|---:|---:|---:|
| MP4 (H.264 + AAC) | 98.046 s / 93.2 fps | 48.6 s / **188.1 fps** | **2.02×** |
| WebM (VP9 + Opus) | 170.881 s / 53.5 fps | 167.283 s / 54.6 fps | 1.02× |
| MKV (FFV1 + PCM) | 138.675 s / 65.9 fps | 136.583 s / 66.9 fps | 1.02× (asm faster) |

The asm-less MP4 row lands on the 93.6-90.0 fps ceiling recorded before this
change and the MKV row on 66.5-66.6, which is what makes the before and after the
same measurement. Only MP4 gains materially: it is the profile whose writer
converts every composited RGBA frame, while VP9 and FFV1 spend their time
elsewhere on this host.

The post-change rows were taken again later the same day, three runs per profile,
one profile at a time, after the load average had fallen below one:

| Profile | run 1 | run 2 | run 3 | median |
|---|---:|---:|---:|---:|
| MP4 (H.264 + AAC) | 48.532 s / 188.4 fps | 48.930 s / 186.8 fps | 50.314 s / 181.7 fps | **186.8 fps** |
| WebM (VP9 + Opus) | 168.076 s / 54.4 fps | 167.197 s / 54.7 fps | 168.263 s / 54.3 fps | **54.4 fps** |
| MKV (FFV1 + PCM) | 136.134 s / 67.2 fps | 135.363 s / 67.5 fps | 135.449 s / 67.5 fps | **67.5 fps** |

Two whole-project exports were started in parallel during the first attempt at
these rows and produced 51.4, 41.1 and 55.0 fps for WebM and MKV, with the host
at a load average of 9.4 and the benchmark process itself holding 601 % CPU.
Those numbers are wrong and are not quoted anywhere: a whole-project row needs
the host at rest, one profile at a time. The MP4 spread above (181.7 to 188.4) is
the honest dispersion of a quiet host.

A 900-frame range was measured first and is recorded here because it disagrees:
it put WebM at 0.98× (53.5 against 52.3 fps). The full row resolves that as noise
from a range too short for VP9's per-frame cost to settle. **Do not quote a
900-frame WebM comparison as evidence either way**; use the full row.

## Rows at the final revision, and one that moved without a code change

Retaken on macOS M5 at `dbb5913c`, whole project, 9 142 frames, 1920x1080
Quality, sequential with the load average printed beside each:

| Profile | Run 1 | Run 2 | Run 3 | Load at start |
|---|---:|---:|---:|---:|
| MP4 | 267.3 fps | 267.0 fps | 266.5 fps | 1.5 / 2.0 / 2.5 |
| WebM | 117.5 fps | 96.0 fps | 94.5 fps | 2.6 / 5.5 / 6.0 |
| FFV1 | 164.8 fps | 164.5 fps | 164.0 fps | 7.8 / 8.5 / 9.7 |

Two things are worth keeping from this sequence rather than only the medians.

The MP4 row is now **266.4-267.6 fps** against the 240.0-267.6 range the page
carried before, and it reproduces to 0.3 % across runs that started at different
loads. That is the settled figure for this host on the shipped SIMD prefix.

The FFV1 row reads **164-165 fps** here against the 152.0-163.7 range recorded
earlier, with no code change between the two: the earlier range was taken while
other work held the host. The difference is the host, not the build, which is
why the row is now stated with its load beside it. The WebM row shows the same
effect more strongly — 117.5 fps with the host nearly idle, then 96.0 and 94.5 as
the load average doubled and tripled — and those three numbers are recorded
rather than replaced by their median, because a median of a drifting sequence
reads like a steady-state measurement and is not one.

The lesson for the next campaign: quote the load average next to a row, and when
the sequence drifts, publish the sequence. A single median invites a later
session to treat an idle-host number as reproducible.
