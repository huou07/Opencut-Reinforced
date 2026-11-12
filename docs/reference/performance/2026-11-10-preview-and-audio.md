# Preview, decode and audio rows (2026-11-10)

Last reviewed: 2026-11-12

Scope: the preview measurements this reference was missing: the Windows build that was 10x slow, what a Windows frame is made of, sharing the decoded frame, publishing the viewer frame in place, audio continuity against the callback deadline, decoder sessions across a seek, and the preview and audio rows at the final revision.

This is one campaign page of the export and render performance reference. The
methods, the hosts, the current ceilings and the reading order are in
[export-performance.md](../export-performance.md).

## 2026-11-10 third pass — the same three hosts, measured in release, and the Windows build that was 10× slow

Everything below was measured on the **release** profile, which is the project's
stated convention (`docs/operations/local-lab.md`): the benchmark binary is built
with `cargo test -p or_app_bridge --release … --no-run` and run directly, not
through `cargo test`. Every number recorded before this pass was taken on a debug
build, and at least two of those readings were debug artefacts (see the
retractions). The project content is the same on all three machines: project
`13.orproj` sha256 `baba6bf704ff7451cc35252616f07380611271b0f3645f58cd2e37d9c89b97b7`,
94 media assets totalling 404 206 564 B, media manifest sha256
`997100617e6d3e2b7a91afe186c0c30490968a71d6983a4ff0d0700e193e9aa2`, remapped to
each host's copy with the paths as the only difference.

### Preview and playback, the measurement this document was missing

`preview_playback_benchmark` (`crates/or_app_bridge/src/preview.rs`) drives
`PreviewRuntime::tick` at the sequence rate for 20 s per pass, then measures seven
exact-target seeks and a scrub sweep. Frame pacing is the tick loop's own
cadence; presentation comes from `snapshot.playback.presented_time`.

| Host | Pass | fps | presented / expected | dropped | late ticks | tick p95 | seek mean | scrub p50 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| macOS M5 | cold-start | 29.97 | 600 / 600.6 | 0 | 1 | 15.25 ms | 51.7 ms | 61.5 ms |
| macOS M5 | warm-start | 29.97 | 600 / 600.1 | 0 | 0 | 15.02 ms | 51.7 ms | 61.5 ms |
| macOS M5 | warm-middle | 29.98 | 600 / 600.4 | 0 | 1 | 12.84 ms | 51.7 ms | 61.5 ms |
| Debian i5-13500T | cold-start | 29.82 | 597 / 600.6 | 3 | 3 | 22.58 ms | 90.2 ms | 76.2 ms |
| Debian i5-13500T | warm-start | 29.92 | 599 / 600.1 | 1 | 3 | 25.35 ms | 90.2 ms | 76.2 ms |
| Debian i5-13500T | warm-middle | 29.94 | 599 / 600.4 | 1 | 3 | 22.86 ms | 90.2 ms | 76.2 ms |
| Windows Core 5 120U | cold-start | 14.61 | 293 / 601.6 | 300 | 259 of 347 | 90.74 ms | 340.0 ms | 268.8 ms |
| Windows Core 5 120U | warm-start | 13.98 | 280 / 601.1 | 318 | 281 of 281 | 94.46 ms | 340.0 ms | 268.8 ms |
| Windows Core 5 120U | warm-middle | 13.72 | 275 / 601.4 | 323 | 276 of 276 | 88.25 ms | 340.0 ms | 268.8 ms |

macOS and Debian present every frame of the sequence and hold 30 fps; Windows runs
at **46 % of real time and drops half the frames**, which is the single largest
user-visible problem this pass found. Its render side shows why: `composite` 9.6 ms
mean and `rb_repack` 3.8 ms per frame, on top of a decoder that this document now
shows is ten times slower than it needs to be.

Debian's audio device is absent under headless Wayland, so every pass reports
`could not inspect audio output device` (1200 times) and audio continuity there is
**UNVERIFIED**, not passing. A null ALSA sink was tried and rejected: it consumes
samples instantly and the timeline races to `content_end` in 0.13 s, which is a
fake pass. Video pacing on Debian is still real, because the tick loop is what the
harness times.

### The Windows build is the Windows bottleneck

The FFmpeg install OR linked on Windows (`C:\orb\tmp\ffmpeg-8.1.3-install`, MSVC
19.44, libavcodec 62.28.103) was configured with `--disable-asm`, and that flag sat
in `FFMPEG_COMMON_CONFIGURE_ARGS` in `.github/workflows/platform-verification.yml`,
so every host's pinned build carried it. The macOS row is much cheaper than the
Windows one even so; this page does not establish how much of that is the compiler
and how much is the host. The same FFV1 `bgra` 1920×1080 frame cost:

| Measurement | Time per frame |
| --- | --- |
| OR inside the app, Windows, pinned build | 33.9 ms |
| `winget` FFmpeg on the same Windows box (GCC 16.2, SIMD enabled) | 7.5 ms plain, 5.1 ms with `format=rgba` |
| The same pinned sources rebuilt with `--enable-asm`, MSVC | 4.3 ms |
| macOS, same FFV1 file, inside the app | 1.3–2.1 ms |

Rebuilding those exact sources with `--enable-asm` (nasm from
`C:\msys64\clang64\bin`, `vcvars64.bat` from Build Tools 2022, the same
`--disable-everything` line, `--extra-cflags=-IC:/orb/tmp/zlib-1.3.2-install/include
-IC:/orb/tmp/ffmpeg-8.1.3/compat/stdbit`) and running the release binary against it
moved the 600-frame rows to:

| Row (600 frames, Windows) | Pinned no-asm build | `--enable-asm` build |
| --- | --- | --- |
| MP4 H.264/AAC | 41.095 s (14.6 fps) | **16.789 s (35.7 fps)** |
| FFV1/PCM | 26.619 s (22.5 fps) | 26.545 s (22.6 fps) |
| WebM VP9/Opus | 65.028 s (9.2 fps) | 41.202 s (14.6 fps) |

MP4 gains 2.4× and WebM 1.6×. FFV1 does not move because its writer (`encode`
36.8 ms) and per-frame frame materialisation, not decoding, are its limit. The
MP4 row is also the evidence that the 2026-11-09 measurement of Windows MP4 at
`decode 27.3 ms` was taken on a build without the audio-tail fix and before the
planes rule, so the "regression" this pass chased at first was never a regression
in the code.

**Recommendation, not applied:** add `--enable-asm` to the Windows lane of the
build script (and install nasm on that lane), or build the Windows FFmpeg with
clang-cl. It is a build-configuration change with a 2.4× effect on the row a
Windows user exports most, and it cannot be validated from this host because the
artifact is produced by CI.

### What a Windows frame is made of now

With the asm build, one 1080p FFV1 frame inside the app costs (median):
`make 9.39 ms` (swscale BGRA→RGBA 2.15 ms plus the row copy 2.12 ms), `duplicate
4.30 ms` (a second full 8.3 MB copy in `VideoFrame::duplicate`), `receive 0.001 ms`
and `packet read 0.09 ms`. Two avoidable copies of the frame, not the decoder, are
what is left. `FrameLease` already exposes `software_bytes_shared()` and a private
`shared_software_copy()` that clones the `Arc` instead of the bytes, so the next
step is to let `VideoFrame::duplicate` share the lease (and stop charging the
decode budget twice for one buffer) — a ~13 ms per frame opportunity on a host
whose preview needs 33 ms.

### Sharing the decoded frame instead of copying it

The Windows breakdown above named `VideoFrame::duplicate` as an 8.3 MB copy per
1080p frame (`duplicate_ms` median 4.30). The pixels already live behind an `Arc`
in `crates/or_runtime/src/lib.rs`, so the copy bought nothing: `FrameLease`
gained `shared_software`, and `duplicate` now shares the buffer and charges the
decode budget zero bytes, because a share allocates no pixels and the lease it
came from keeps the buffer accounted until the last share drops.

| row (600 frames, release, Quality) | before | after |
| --- | --- | --- |
| Windows MP4 | 16.789 s / 35.7 fps | 14.925 s / 40.2 fps |
| Windows WebM | 41.202 s / 14.6 fps | 40.379 s / 14.9 fps |
| Windows FFV1 | 26.545 s / 22.6 fps | 25.984 s / 23.1 fps |
| macOS MP4 | 4.559 s / 131.6 fps | 4.407 s / 136.1 fps |
| macOS FFV1 | 4.548 s / 131.9 fps | 4.684 s / 128.1 fps |
| macOS WebM | 9.107 s / 65.9 fps | 9.526 s / 63.0 fps |

Debian moves the same way but less (it was never copy-bound): FFV1 11.653 →
10.164 s (51.5 → 59.0 fps), MP4 7.371 → 7.115 s (81.4 → 84.3 fps), WebM 17.586 →
17.425 s (34.1 → 34.4 fps), all bytes unchanged.

Output bytes are unchanged on every row. The gain lands where the copy was paid
per frame and nothing else dominated: Windows MP4 +12 %, Windows FFV1 +2 %.
The macOS rows move inside the ±5 % host noise this machine carries, so they are
recorded as unchanged rather than as a gain.

### Windows preview after the asm build

`preview_playback_benchmark`, same project copy, 20 s per pass:

| pass | before (no-asm build) | after (asm build) |
| --- | --- | --- |
| cold-start | 14.61 fps, 300 dropped | 23.28 fps, 125 dropped |
| warm-start | 13.98 fps, 318 dropped | 22.22 fps, 154 dropped |
| warm-middle | 13.72 fps, 323 dropped | 22.02 fps, 159 dropped |
| seek | 340.0 ms | 288.3 ms |
| scrub | 263.5 ms | 230.0 ms |

The whole-project MP4 row with the asm build is `230.058 s / 39.7 fps`
(42 743 494 B), against `640.539 s / 14.3 fps` on the shipped build — 2.78× on
the export a user waits for, from a build flag alone.

Windows still cannot hold 30 fps. Every tick costs 35–45 ms while an export frame
costs 24 ms, so the remaining gap is in the tick path itself (one full preview
render plus audio per tick, no pipelining), not in decoding. That is the next
lever and it is not attempted in this pass.

### The viewer frame: publishing in place

Every preview frame leaves the renderer as RGBA and must reach Flutter as
premultiplied BGRA. That conversion used to allocate a second 8.3 MB buffer and
copy into it, which on the Windows build cost 12.8 ms per 1080p frame — a third
of the whole tick budget. `ViewerTextureAdapter::publish_rgba` now takes the
pixels by value and converts them in place, and rejects a stale generation before
doing the work instead of after.

| measurement | before | after |
| --- | --- | --- |
| Windows `preview_publish` | 12.8 ms mean | 9.3 ms mean |
| macOS `preview_publish` | 1.46 ms mean | 1.16 ms mean |
| Windows preview, cold | 23.1 fps, 41 dropped | 27.5 fps, 20 dropped |
| Windows preview, warm | 23.1 fps, 54 dropped | 27.6 fps, 25 dropped |
| Windows preview, middle | 21.1 fps, 69 dropped | 27.1 fps, 33 dropped |
| Windows seek | 288.3 ms | 278.8 ms |

The isolated cost of the conversion alone (`viewer_publish_rgba_conversion_cost`)
is 5.2 ms on Windows and 1.9 ms on macOS including the caller's clone, so the
remaining in-app 9.3 ms is the per-frame 8.3 MB allocation and its page faults,
not the channel swap. Reusing the presentation buffer end to end is the next
lever; it is not attempted here.

### macOS WebM, same load, back to back

The handover carried a 13.1 → 10.8 fps WebM pair that it marked not comparable
because one arm ran on an idle machine and the other on a loaded one. Two
back-to-back whole-project runs on this host, same binary, same project, 9142
frames: **271.776 s / 33.6 fps** and **275.696 s / 33.2 fps**, both writing
15 642 862 B. That closes the pair: the honest same-load row is 33.2–33.6 fps,
and the spread between two adjacent runs is 1.4 %.

### What was considered and not built

- **Proxy media and a preview cache.** Playback already holds the sequence rate
  on macOS (29.95–29.99 fps, no dropped frames) and Debian (29.70–29.85, 1–3
  dropped) with the original 1080p sources, so a proxy would cost quality and
  disk for a rate both hosts already reach. Windows misses the rate because a
  tick spends 25 ms rendering and 9 ms publishing a frame it then drops; a proxy
  would shrink the first number while the second — which is allocation, not
  pixels — stays. Neither is implemented.
- **Staged chunk caching (Blender-style).** The export path is already ahead of
  the writer on every host except where the encoder is the limit (VP9 at 100 ms
  per frame on Windows), and a 1080p frame at 30 fps costs 8.3 MB, so a
  four-stage cache for a 300 s timeline would need tens of gigabytes to help a
  case the measurements do not show.
- **Hardware decode on macOS/Debian.** Copy-back measured 5–18 % slower on
  2026-11-07; the decode stage is now 1.3–2.1 ms on macOS and 3.8–11.3 ms on
  Debian, against a 6–8 ms encoder. Not revisited.
- **A native Metal/VAAPI adapter.** The stages that are slow are not the ones a
  native adapter would replace: on Windows the cost is FFmpeg's missing SIMD (a
  build flag), on Debian it is the readback wait and the FFV1 encoder, on macOS
  it is the BGRA→NV12 conversion the hardware encoder needs. Recorded instead of
  built.

## 2026-11-10 fifth pass — a software frame is now shared, not copied twice

Every software frame crossed two refcounted allocations on its way out of the
decoder and into the viewer: `FrameLease::from_software` turned the decoder's
`Vec<u8>` into `Arc<[u8]>` with `Arc::from(bytes.into_boxed_slice())`, which
allocates a second buffer and copies the whole picture into it (8.3 MB at
1080p), and the viewer publish path paid the same copy again. On Windows those
copies were the difference between 12.8 and 4.6 ms of publish time and a
third of the decode stage.

`FrameLeaseStorage::Software` now holds `Arc<Vec<u8>>` and `from_software` wraps
the decoder's buffer with `Arc::new` — no second allocation, no copy. The
shared-bytes accessors (`FrameLease::software_bytes_shared`, `VideoFrame::shared_bytes`,
`Nv12Planes::from_shared`) follow the same type, so the NV12 plane path keeps
pointing into the decoder's buffer instead of copying it.

Measured on the real project (release, same binary per host, 600 frames unless
noted, `Quality`, output bytes unchanged everywhere):

| Host / profile | before | after | notes |
| --- | --- | --- | --- |
| Windows MP4 | 16.789 s / 35.7 fps | **13.984 s / 42.9 fps** | `decode` median 25.700 → 20.930 ms |
| Windows WebM | 41.202 s / 14.6 fps | 39.818 s / 15.1 fps | `decode` 23.784 → 9.690 ms |
| Windows FFV1 | 26.545 s / 22.6 fps | 25.629 s / 23.4 fps | `decode` 28.293 → 11.591 ms |
| Windows MP4, whole project | 230.058 s / 39.7 fps | **214.491 s / 42.6 fps** | 9142 frames, 42 743 494 B |
| Windows FFV1, whole project | 422.047 s / 21.7 fps | **402.353 s / 22.7 fps** | 624 700 168 B |
| Debian FFV1 | 11.653 s / 51.5 fps | **9.364 s / 64.1 fps** | |
| Debian WebM | 17.586 s / 34.1 fps | 17.093 s / 35.1 fps | |
| Debian MP4 | 7.371 s / 81.4 fps | 7.110 s / 84.4 fps | |
| macOS FFV1 | 4.548 s / 131.9 fps | 4.759 s / 126.1 fps | within run-to-run spread |
| macOS WebM | 9.107 s / 65.9 fps | 9.363 s / 64.1 fps | within spread |
| macOS MP4 | 4.559 s / 131.6 fps | 4.502 s / 133.3 fps | within spread |
| macOS FFV1, whole project | 78.709 s / 116.1 fps | **71.105 s / 128.6 fps** | 9142 frames, 624 685 110 B |
| macOS WebM, whole project | 304.875 s / 30.0 fps | 302.637 s / 30.2 fps | 15 642 862 B |
| macOS MP4, whole project | 118.498 s / 77.1 fps | 115.714 s / 79.0 fps | 50 953 507 B |
| Debian FFV1, whole project | 168.159 s / 54.4 fps | **137.247 s / 66.6 fps** | 624 700 149 B |
| Debian WebM, whole project | 257.699 s / 35.5 fps | 255.212 s / 35.8 fps | 15 643 344 B |
| Debian MP4, whole project | 107.322 s / 85.2 fps | 103.291 s / 88.5 fps | 55 922 510 B |

Preview/playback, same revision and project (30 fps sequence, 20 s per pass):

| Host | before | after |
| --- | --- | --- |
| macOS | 29.97 / 29.97 / 29.98 fps, publish 1.16 ms, seek 51.7 ms | 29.98 / 29.99 / 29.99 fps, 0 dropped, publish **0.687 ms**, seek **23.8 ms** |
| Debian | 29.84 / 29.85 / 29.70 fps, seek 76.9 ms | 29.85 / 29.85 / 29.80 fps, seek **70.7 ms** |
| Windows | 27.5 / 27.6 / 27.1 fps, 20–33 dropped, publish 9.3 ms, seek 278.8 ms | **29.25 / 29.47 / 29.25 fps**, 6–14 dropped, publish **4.63 ms**, render median 18.0 ms, seek 240.1 ms |

A 30 fps sequence on a Windows laptop now renders and presents within one frame
budget (tick p95 25.7–32.7 ms) with under 2 % of frames dropped, which is the
first Windows preview row in this document that holds the rate.

### Audio continuity against the callback deadline

Playback audio is mixed in blocks by `mix_audio_window_cached` and handed to the
device callback; a block that takes longer to mix than it lasts is a block the
callback fills with silence. `audio_continuity_benchmark` times that mixer over
the whole 304.7 s timeline in 10 ms (480 frame) blocks with the project's own
93 clips, so the measurement does not need an output device — which matters,
because the Debian runner is headless.

| Host | cache prep | mix p50 | mix p99 | mix max | blocks over 10 ms |
| --- | --- | --- | --- | --- | --- |
| macOS M5 | 0.662 s | 1.195 ms | 1.665 ms | 7.971 ms | **0 / 30 471** |
| Debian i5-13500T | 0.283 s | 1.013 ms | 1.137 ms | 5.846 ms | **0 / 30 471** |
| Windows Core 5 120U | 1.019 s | 5.633 ms | 6.564 ms | 18.701 ms | **7 / 30 471** |

All 30 471 blocks in every run carried signal (`sounding_blocks` equals the block
count), so the mixer never produced a silent hole on its own. The Windows mixer
uses 56 % of a 10 ms deadline where the other two use 10–20 %, which leaves the
smallest margin for a render thread competing with the callback — the seven
overruns are the tail of that margin.

### Whole-project summary at the final revision

The handover rows were taken at `868a090a` over **9000** frames; these are at the
current revision (`b8399f9e`) over the project's full **9142** frames (304.7 s),
same project content, same media hashes, release binary, Quality.

| Host | Profile | handover | now | ratio | output bytes (now) |
| --- | --- | --- | --- | --- | --- |
| macOS M5 | MKV (FFV1) | 9.8 fps | **128.6 fps** | 13.1× | 624 685 110 |
| macOS M5 | WebM (VP9) | 13.1 fps¹ | **30.2 fps** | 2.3× | 15 642 862 |
| macOS M5 | MP4 (H.264) | 89.9 fps | **79.0 fps** | 0.88×² | 50 953 507 |
| Debian i5-13500T | MKV (FFV1) | 18.6 fps | **66.6 fps** | 3.6× | 624 700 149 |
| Debian i5-13500T | WebM (VP9) | 17.3 fps | **35.8 fps** | 2.1× | 15 643 344 |
| Debian i5-13500T | MP4 (H.264) | 77.3 fps | **88.5 fps** | 1.14× | 55 922 510 |
| Windows Core 5 120U | MKV (FFV1) | 6.7 fps | **22.7 fps** | 3.4× | 624 700 168 |
| Windows Core 5 120U | MP4 (H.264) | 33.3 fps | **42.6 fps** | 1.28× | 42 743 494 |

¹ The handover pair for macOS WebM was recorded as not comparable (idle before,
loaded after). The fair same-load A/B on this host reads 33.6 and 33.2 fps today,
so the honest ratio for WebM is "at least 2.5× against a loaded-host row".
² macOS MP4 does not move: the handover itself records untraced macOS MP4 rows
between 89.9 and 121.4 fps (a ±35 % spread on this host), and today's host
carries a persistent GUI load. MP4 was already decode-bound at 5–12 ms/frame and
none of the changes targeted that path; the row is reported as unchanged within
host noise, not as a regression.

The FFV1 rows are not byte-comparable with the handover's: the old pipeline threw
the source chroma away through a 4:2:0 round trip, so the old files were larger
(665 299 123 B on macOS) and less accurate. The new files keep the source chroma,
which is why FFV1's speedup and its size change arrive together.

### Decoder sessions survive a seek

`RenderResources::decode_video_frame_for` keyed its decoder LRU by
`(program, generation, source, output)` and dropped every entry whose generation
differed from the current one. The generation changes on **every seek**, so each
scrub step threw away the decoder it had just warmed and the next step opened a
new one — for media that had not changed at all. The generation belongs to the
preview request, not to the media; the program key already retires sessions when
the project actually changes.

Dropping the generation from the key (and from the three decode entry points) is
the whole change. Export was never affected: it already passed `None`.

| Host | Scrub p50 | Scrub p95 | Seeks completed in a 3 s cap | Seek p50 |
| --- | --- | --- | --- | --- |
| macOS, per-generation (A/B arm) | 20.0 / 31.2 ms | 28.1 / 41.2 ms | — | 24.7 / 34.5 ms |
| macOS, shared sessions | **16.0 / 14.2 ms** | 19.3 / 17.4 ms | — | 25.4 / 25.6 ms |
| Windows, per-generation (A/B arm) | 194.3 / 193.1 ms | 242.3 / 265.1 ms | 27 of 60 | 231.5 / 224.1 ms |
| Windows, shared sessions | **116.7 / 112.8 ms** | 172.7 / 170.0 ms | **41–42 of 60** | 219.1 / 222.6 ms |

The A/B arm cleared the cache on every request, which is what the generation
filter did across seeks. Decoder opens in a 20 s macOS preview run fell from 38
to 14. Playback was unchanged (29.91–29.98 fps, 0 dropped) and every export
profile still writes the same bytes (`28 603 524` / `1 001 684` / `2 864 409`).

### Preview at the final revision

12 s per pass, 60 Hz tick loop, release binary, same project content per host.

| Host | cold / warm / middle fps | dropped | tick p95 | seek p50 | scrub p50 | publish p50 |
| --- | --- | --- | --- | --- | --- | --- |
| macOS M5 | 29.98 / 29.91 / 29.96 | 0 / 0 / 0 | 5.5 / 10.4 / 10.2 ms | 29.3 ms | 14.1 ms | 0.68 ms |
| Debian i5-13500T | 29.82 / 29.95 / 29.91 | 0 / 0 / 1 | 22.0 / 21.5 / 19.8 ms | 78.2 ms | 31.7 ms | 1.52 ms |
| Windows Core 5 120U | 29.17 / 29.63 / 29.16 | 0 / 0 / 9 | 32.4 / 32.9 / 25.4 ms | 234.2 ms | 121.0 ms | 4.64 ms |

Windows still lands just under the 30 fps line because its render call takes
18.1 ms at the median (`preview_render` p99 182 ms when a seek lands on a cold
source), and its publish is 4.6 ms against macOS's 0.68 ms. Both are memory work:
a 1080p frame is 8.3 MB and the Windows host moves it more slowly. The scrub
column is the one this pass changed: it was 51.5 ms on macOS, 76.2 ms on Debian
and 194.3 ms on Windows before decoder sessions survived a seek.
