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
shipped x86 build lost both the SSE/AVX paths and the hand-written x264/vp9
assembly helpers. The decode rows move less than on arm64 (1.10–1.14× against
1.35–2.28×) because this host's software H.264 decode was already fast enough that
the conversion after it dominates less of the total.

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

The Windows lane remains **BLOCKED** for direct measurement: the host's SSH
service was refused for the whole session, and the interactive desktop session
requirement (documented in
[local-lab.md](../../operations/local-lab.md)) cannot be met over SSH anyway. The
2026-11-07 note that an ad-hoc MSVC asm build aborted the export path with
`0xC0000005` is the one thing to re-check on that host; it came from an ad-hoc
build, not this pinned lane, and this lane's macOS and Debian builds run the
whole export suite clean.
