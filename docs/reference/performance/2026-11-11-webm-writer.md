# The writer thread was the WebM serializer (2026-11-11)

Last reviewed: 2026-11-12

Scope: the trace that split the writer into preparation and encode, the next-frame preparation worker, the paired 600-frame and whole-project runs, what is left on WebM, and the preview and audio rows at that revision.

This is one campaign page of the export and render performance reference. The
methods, the hosts, the current ceilings and the reading order are in
[export-performance.md](../export-performance.md).

## 2026-11-11 — the writer thread was the WebM serializer

Last reviewed: 2026-11-11

Revision `51d4a17f` on top of `6efd218c`. The workload is the owner's real
project (`13.orproj`, 9 142 frames, 1920×1080, Quality) with its media; the
600-frame rows are the same project truncated with `OR_PROJECT_BENCH_FRAMES`.

### What the trace showed

`OR_ENCODER_TRACE=1` splits `write_video_frame` into the preparation half
(`frame::Video::new`, the row repack and the swscale pass) and the encoder half
(`send_frame` plus `drain_video_packets`). On macOS at 600 frames:

```
OR_ENCODER_TRACE frames=600 prep_ms_per_frame=11.399 send_ms_per_frame=11.565
                 alloc=0.001 copy=0.322 scale=11.076
```

Preparation is half of the writer thread and 99 % of it is the swscale pass.
The row copy is 0.32 ms and allocation is nil, so the cost is the colour
conversion itself, not the buffer movement around it. Those split numbers carry
the host load of the moment; the standalone probe below was re-taken on the idle
machine, where one RGBA→YUV420P 1080p conversion costs 4.63 ms/frame through the
pinned libraries against 1.63 ms/frame for an asm-enabled FFmpeg (8.741 ms and
3.07 ms on the loaded host — the ratio is what repeats).

`ps` summed over the process during a real WebM export gave 347–382 % of ten
logical cores: about six cores idle while one thread alternated between
converting and encoding.

Two facts shaped the fix:

- `scaling::Context` owns a raw `*mut SwsContext` and is not `Send`, so a scaler
  cannot be handed to another thread. The worker has to build its own.
- FFmpeg's `threads` AVOption for libswscale defaults to 1 and `sws_getContext`
  never changes it. Enabling it needs the slice API (`sws_receive_slice`), not
  `sws_scale`, and a CLI probe of `scale=threads=8` bought only 15 % while burning
  more CPU. Intra-frame parallelism was the wrong axis.

### The change

`write_video_frame_owned` takes ownership of the rendered buffer and hands it to
a preparation thread that owns its own scaling context; the writer thread then
encodes the oldest prepared frame. Depth is one frame and results are taken in
submission order, so frame order and the bitstream are unchanged. FFV1 has no
scaler and keeps the inline path. `OR_EXPORT_PREP=inline` forces the serial
writer back on for paired runs on one binary.

`crates/or_media/src/encoder.rs` (`write_video_frame_owned`, `PackedVideoPrep`,
`repack_packed_frame`) and `crates/or_app_bridge/src/preview.rs` (the writer loop
hands the buffer over).

### 600 frames, three interleaved runs per arm on one binary

The macOS host was idle for these rows (load average 2.4). An earlier set of
runs on the same code was taken while the machine carried other work and read
19 % instead of 36 %; load is not a detail on a fanless laptop, so the idle rows
below replace them.

| Host | Profile | Inline | Pipeline | Change |
|---|---|---:|---:|---:|
| macOS M5 | webm | 72.8 / 72.3 / 70.6 fps | **100.5 / 96.9 / 95.0 fps** | +36 % |
| macOS M5 | mkv | 84.9 / 84.0 / 81.3 fps | 84.2 / 81.6 / 82.7 fps | — |
| macOS M5 | mp4 | 88.7 fps | 92.9 fps | noise |
| Debian i5-13500T | webm | 35.9 fps | **53.0 fps** | +47 % |
| Debian i5-13500T | mkv | 64.5 fps | 63.9 fps | — |
| Debian i5-13500T | mp4 | 85.4 fps | 85.3 fps | — |
| Windows Core 5 120U | webm | 21.2 fps | **28.1 fps** | +33 % |
| Windows Core 5 120U | mkv | 41.5 fps | 41.5 fps | — |
| Windows Core 5 120U | mp4 | 64.5 fps | 65.9 fps | noise |

Output bytes are identical on every row (webm 1 046 196, mkv 28 603 524, mp4
2 866 159 macOS / 3 389 778 Debian / 2 602 736 Windows), and the decoded video
and audio of all three profiles are bit-identical between the two paths:

| Profile | Decoded video | Decoded audio |
|---|---|---|
| webm | `83388b57edda197bda0d8b6cbf33168f` | `3e09566a45c4b950943f4281ba677109` |
| mkv | `bd1386bf9bbf65eedd07f2ee93f74cff` | `e24213d280c1f7e44e51df5735347175` |
| mp4 | `5ec58d5bf89d52d2eb9cdad0d99b46c5` | `f4b6875752965bacc88f73ea4581fffe` |

### Whole project, 9 142 frames

Only WebM can change: FFV1 has no scaler and the MP4 profile takes the NV12
path, so both keep the inline writer. Paired runs on one binary, macOS idle
(load average 2.4–3.5):

| Host | Profile | Inline | Pipeline | Bytes |
|---|---|---:|---:|---:|
| macOS M5 | webm | 73.3 / 61.7 fps | **83.6 / 79.7 fps** | 16 315 944 |
| Debian i5-13500T | webm | 37.0 fps | **54.0 fps** | 16 316 418 |
| Windows Core 5 120U | webm | 32.0 / 20.7 fps | **30.8 / 30.8 fps** | 16 316 417 |

Single-arm whole-project rows at this revision, for reference: macOS mp4
171.0 / 175.9 fps (50 988 432 / 50 988 455 B) and mkv 155.4 / 152.0
(624 685 110 B); Debian mp4 93.6 / 90.0 (55 958 519 B) and mkv 66.6 / 66.5
(624 700 149 B); Windows mp4 86.9 / 86.3 (42 777 751 B) and mkv 44.1 / 43.9
(624 700 168 B).

The macOS whole-project rows were taken on a machine whose load average moved
between 2.4 and 7.7 during the series, and the same binary gave mp4 anywhere from
94 to 176 fps depending on that load. Read a macOS whole-project number only next
to its pair. The Windows inline arm lost a third of its throughput on the second
rep while the pipelined arm held 30.8 both times, which is the stability the
extra thread buys when the host is also running an antivirus scan.

### What is left on WebM

Measured again on the idle host, because the first set of ceiling numbers was
taken while the machine was busy and overstated the ceiling by more than 2x:

| | 600 frames | fps |
|---|---:|---:|
| libvpx-vp9 CLI, 10 threads, on the rendered content | 5.167 s | 116 |
| libvpx-vp9 CLI, 12 threads, same source | 5.194 s | 115 |
| app, pipelined writer | 5.857 s | 102 |

So the app now reaches 88 % of what libvpx alone can do on this content, and the
remaining writer-thread time is libvpx itself: at the new revision the traced
`encode` stage is 8.06 ms/frame median while the conversion has moved off the
thread.

The one remaining conversion cost is the `--disable-asm` build. Measured on the
idle host: one RGBA→YUV420P 1080p conversion costs 4.63 ms/frame through the
pinned libraries and 1.63 ms/frame through an asm-enabled FFmpeg — 2.8x, the same
ratio the loaded run showed. That is a packaging change, not a code change, and
it is the one item here that a user does not get until the external FFmpeg lane
stops passing `--disable-asm`
(`.github/workflows/platform-verification.yml:23-40`). The local Windows build
used for these Windows rows already has asm enabled; the shipped Windows DLLs do
not. Note that the asm reference is a different FFmpeg version (9.0.1 against the
pinned 8.1.3), so the ratio is the claim, not the absolute value.

**Resolved on 2026-11-12.** The recipes no longer pass `--disable-asm`, and a
same-version A/B on macOS arm64 put the writer's encode row at 1.59× (2.490 s
against 1.567 s for 300 frames) and decode-to-RGBA at 2.28×. See
[2026-11-12-simd-build.md](2026-11-12-simd-build.md).

### Preview and audio at this revision

| Host | Preview fps (cold/warm/middle) | dropped | seek p50 | scrub p50 | Audio mix mean / max | Overruns |
|---|---|---|---:|---:|---|---:|
| macOS M5 | 29.85 / 29.95 / 29.95 | 2 / 0 / 0 | 28.2 ms | 16.6 ms | 0.005 / 0.081 ms | 0 of 30 471 |
| Debian i5-13500T | 29.87 / 29.98 / 29.90 | 2 / 0 / 2 | 60.5 ms | 28.8 ms | 0.007 / 0.079 ms | 0 of 30 471 |
| Windows Core 5 120U | 29.44 / 29.88 / 29.90 | 2 / 2 / 2 | 129.1 ms | 73.4 ms | 0.020 / 5.863 ms | 0 of 30 471 |

The audio numbers are the effect of `72fbeae1`: the mixer used to scan all 93
clips and every cached chunk on every 10 ms block, which cost 5.63 ms of a 10 ms
deadline on Windows and overran it 7 times in 30 471 blocks. The cached chunks
now carry an end time and the mixer jumps to the first chunk that can still
overlap the block, so the same mix runs in 0.021 ms and never overruns, including
while a preview plays and seeks at the same time.
