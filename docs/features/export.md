# Feature — Export

Last reviewed: 2026-12-30

Scope: turning a project into a playable file — profiles, job behaviour, failure
semantics, and how an export is validated.

## Profiles

| Profile | Container | Video | Audio | Where |
|---|---|---|---|---|
| Lossless | Matroska | FFV1 | PCM S16LE, 48 kHz stereo | desktop, Android |
| Delivery | WebM | VP9 | Opus, 48 kHz stereo | desktop, Android (verified on emulator) |
| H.264 delivery | MP4 | H.264 (VideoToolbox, NVENC, Media Foundation or VAAPI; x264 fallback) | AAC, 48 kHz stereo | desktop |

MP4 is offered on every desktop. The core does not name one encoder: it walks a
preference list and commits to the first candidate the linked FFmpeg carries
*and* this machine can open. The order is `h264_videotoolbox`, `h264_nvenc`,
`h264_mf`, `h264_vaapi`, `h264_open`, then `libx264` — a name the package does
not carry is simply skipped, and a carrier is proved before it is used: NVENC
asks for a CUDA device, Media Foundation and VideoToolbox open on a 64×64 NV12
frame, and VAAPI builds its own device and frame pool and pushes a frame through
it. A machine that has no matching device therefore falls through to the next
encoder instead of failing the export. The macOS package carries VideoToolbox,
the Windows package carries NVENC and Media Foundation (the operating system's
own encoder, hardware-backed when the driver exposes a hardware MFT), and the
Linux package carries NVENC, VAAPI and x264, so MP4 export works on all three
without a platform branch in the profile code. Every package also carries AAC.
The same probe answers the UI: `or_media::describe_export_capability` reports
which profiles this build can write and which encoder it would use, the bridge
exposes it as `export_capabilities()`, and the app reads it once per launch.
The richer `or_media::probe_h264_encoders` report records every candidate the
build carries, whether it opened and why not, together with the decoders, the
GPU adapter and the backend the preview device uses; Settings → Performance
shows it and the export dialog names the planned encoder.
Consequences in the surface: the Export dialog lists only formats whose encoder
opens, starts on the engine's preferred profile instead of a hardcoded platform
default, and shows a warning line when MP4 is missing; Settings → Resources
lists MP4/WebM/lossless as Ready or Unavailable with the encoder name. A build
whose only working encoder is FFV1 says so rather than offering an MP4 export
that would fail.

### ProRes in QuickTime

`ExportProfile::ProresMovPcmS16le` writes one `.mov` with ProRes 422 video
(`prores`, ten-bit 4:2:2, never converted to a 4:2:0 delivery format) and
uncompressed 48 kHz stereo PCM audio. It is the profile an editor hands to
another editor or a grade: intra-only frames, fast to seek, no second
generation before the other program starts.

The encoder is a native FFmpeg component, not an external library, so the
packaged FFmpeg build must enable it. The shared export allowlist
(`FFMPEG_EXPORT_CONFIGURE_ARGS` in `.github/workflows/platform-verification.yml`)
names `prores`, and `scripts/build_linux_ffmpeg.sh` fails the build if
`CONFIG_PRORES_ENCODER` did not configure — presence in a configure line is not
evidence, which is the same rule the H.264 encoders follow. A build without it
reports `prores_available: false`, the Export dialog does not offer the format,
and the writer's refusal names the missing encoder rather than producing a file
with the wrong codec.

Selected by `--destination x.mov`, `--profile prores` (aliases
`prores_mov_pcm_s16le`, `mov`), or the dialog's **ProRes (QuickTime)** row.
Quality is not offered: the profile has no rate-control ladder in this writer,
so the dialog hides the choice the same way it hides it for FFV1.

### Audio-only export

`ExportProfile::WavPcmS16le` writes one 48 kHz stereo 16-bit PCM WAV and renders
no picture at all. It is a **stem**, not a video file with the frames dropped:
`export_program` returns through `export_audio_stem` before it opens any video
writer, so exporting a ten-minute timeline's audio costs the mix and one PCM
pass. Measured on a 10:00 project with 234 audio clips: 1.035 s against 66.215 s
for the same timeline as MP4, with `ffprobe` reporting `duration=600.000000`.

The mixer is the video export's own `write_export_audio_until` helper, so the
limiter, the noise gates and the per-clip DSP cannot drift between a stem and the
audio inside a video. `ExportProfile::writes_video()` and `extension()` exist so a
caller asks rather than matching on variants.

Selected by extension (`--destination x.wav`) or by name (`--profile wav`, aliases
`wav_pcm_s16le` and `audio`), or from the Export dialog's **Audio only** choice.
The dialog drops the resolution and encoder rows for a stem — it renders no
frames, so a resolution dropdown and an encoder line would be describing work
that will not happen — and replaces them with the format the file will carry.
`ExportProfile.writesVideo` is the single answer both the dialog and the summary
read, so a new profile cannot be half-handled.

**FLAC and MP3 are not offered, and that is a build fact rather than an omission
of the sheet.** The packaged FFmpeg is configured from an explicit allowlist
(`scripts/build_linux_ffmpeg.sh`): it carries the FLAC and MP3 *decoders* — those
files import and decode — but no `flac` encoder or muxer and no `libmp3lame`, and
the export path has no audio-only branch except the WAV writer. Adding FLAC means
the `flac` muxer plus its native encoder in the allowlist and a second audio-only
writer path; MP3 additionally means a new build dependency. Measured from the
rebuilt prefix on 2026-12-14: neither appears under `ffmpeg -encoders` or
`-muxers`, while both decoders are listed.

### Image sequence

`ExportProfile::PngSequence` writes a **folder** of numbered lossless RGBA PNGs
(`frame_000001.png` onward) and carries no audio. The destination is a directory,
so the validation rule is different: an absolute path that is not an existing file,
rather than a required suffix on a file name. Publication is a directory rename —
frames are written to a staging folder beside the destination and the folder is
moved once — so a cancelled export leaves nothing that looks like a finished
sequence.

The renderer is asked for packed RGBA rather than the NV12 planes a hardware
encoder takes, because a sequence that reached for NV12 would silently drop the
alpha channel it exists for. Measured on the 10:00 reference project: 18 000 frames
in 72.2 s, 3.4 GB, `ffprobe` reporting `pix_fmt=rgba`.

Selected by `--destination DIR.png` or `--profile png` (aliases `png_sequence`,
`sequence`). The Export dialog offers it as **Exact frames (PNG sequence)**, and
asks for a FOLDER rather than a file name.

### Delivering to the folder you delivered to last time

Re-rendering an episode after an edit is the ordinary second delivery, and it
usually goes to the same folder as the first. That used to be refused — "the
image sequence folder is not empty; choose a new folder" — which made the person
rename the folder or lose the reuse they were relying on, exactly when the reuse
was worth the most.

A sequence export now replaces that folder **in place**, so the same address is
both the source of the unchanged frames and the destination of the new ones:

- The folder is moved aside to `.{name}.or-sequence-held-{pid}` before the writer
  opens, and the new frames are written to a staging folder as usual. Nothing is
  deleted while the render runs, so an interrupted refresh could still have put
  the old delivery back — and does: a writer dropped without `finish()` renames
  the held folder back, so a failed refresh leaves yesterday's frames rather than
  an empty folder or half a sequence.
- `sequence_refreshes_in_place` decides which path to take, and it compares the
  two addresses as FOLDERS (`fs::canonicalize`), not as strings: `/a/seq`,
  `/a/seq/` and `/a/./seq` are one place, and a string comparison would have sent
  a refresh down the first-write path where it would have been refused for being
  non-empty.
- A folder holding anything that is not a frame of this sequence is still
  refused, by name — replacing it would destroy a file the person never offered.
  The frame-name rule is shared with the reader (`is_frame_name`) so "what counts
  as a frame" has one answer rather than two that disagree.
- The choice is keyed on the address the CALLER named, not on whether any frame
  could be copied: an edit that touched every frame still means "this folder",
  and refusing it because the reuse plan found nothing to reuse would be the old
  refusal wearing a new reason.

The dialog's sentence follows the request: it promises the copy whenever the
project has a delivery to copy from, and says that choosing the same folder again
replaces it in place once the new frames are written. Measured lane: the second
export copies the magenta-marked frame the first one delivered, and the plan
sidecar beside the folder is rewritten after the frames are published.

**Not claimed:** an encoded profile still cannot take part of another delivery —
an MP4 is one inter-frame stream — so `--reuse-from` is refused for anything but
`--profile png` and the dialog offers the reuse only for the sequence.

### What the plan knows about a frame that has no clip

A render plan digests each clip: its identity, its span, and the settings the
renderer resolves for it. That answers "did this clip move" for every edit that
belongs to a clip, and it answered wrong for the edits that do not.

A shutter gathers light across sub-frame instants for **every** frame, and a
canvas decides the geometry every clip is scaled into — neither is attached to a
clip, so neither appears in any clip's digest. Opening a 180° shutter on a
144-frame project left the plan byte-identical, and the three surfaces that read
it all said the same wrong thing:

- `or timeline plan --since` answered **0 of 144 frames changed**.
- `--reuse-from` therefore copied the previous delivery's frames over a render
  that would now smear.
- `or project receipt` compared a delivered file against the project, found no
  clip difference, and printed "this project would render the same settings".

Both records now carry a sequence block (`PlanSequence`, `SnapshotSequence`)
holding the shutter in basis points and the canvas, and both digests cover it. A
plan whose sequence moved dirties every frame **before** any per-clip comparison,
because no clip moved and every frame still differs. A receipt reports the
exposure as a NAMED difference — `shutter`, `canvas` — rather than as a count of
clips, because "every clip agrees, but the delivery was exposed differently
(shutter changed)" is a sentence a person can act on and "0 clips moved" is not.

Two shapes of the same rule follow from it:

- A plan or receipt written **before** these fields existed still reads. It reads
  as the defaults, so a project that states something else is then reported as
  differing — "redo it" is the safe answer for a record that never claimed the two
  renders agreed. Refusing the file would have made every stored plan unreadable
  instead.
- The audio-side sequence settings are deliberately NOT in it. A master gain
  changes no picture, so including it would re-render eighteen thousand frames for
  a fader move.

Measured: the same one-command sequence (`plan --save`, `set-shutter 5000`,
`plan --since`) now answers `144 of 144 frames changed (100.0 %)` and the plan's
first line reads `144 frames at 24/1 · 180° shutter (6 samples per frame), no
sequence canvas`. Closing the shutter again restores the saved plan's digest and
dirties nothing.

The receipt a person opens names the exposure too. It used to list every clip
difference and nothing else, so a delivery that moved only its shutter was
answered with a sentence and no row — and a reader scanned for a clip that was
not there. `Sequence shutter changed` is now a row of its own, keyed so a lane
can find it.

### The refusal table is held by a lane, not by a comment

`exportRefusalSentence` carried the paragraph "Every code the export bridge can return
has a sentence here" for several rounds while four codes were missing from it. The
photograph of the gap:

| code | how it reached the table | what a person read |
|---|---|---|
| `EXPORT_QUEUE_FULL` | the job submit returns `("CODE", "message")` tuples | "another export is queued or running" |
| `EXPORT_JOB_CAPACITY` | the same tuple table | "export job history is full; wait for active work to finish" |
| `EXPORT_RUNTIME_UNAVAILABLE` | the same tuple table | "the export runtime is shutting down" |
| `EXPORT_CANCELLED` | the JOB record carries its own code | "export was cancelled" |

The first three are in one shape and the fourth in another, which is why an audit that
looked only at `ExportResponse::failure("CODE", ...)` calls saw a complete table.

The table is now checked against the bridge's own source:
`crates/or_app_bridge/tests/export_refusal_sentences.rs` reads every ALL-CAPS literal
that names an export out of `crates/or_app_bridge/src/preview.rs` and requires one in
`exportRefusalSentence`. All four have sentences now, and the comment says the promise
is held rather than asserted.

## Generated assets at a higher export frame rate

The export dialog reads the project's AI generation status when it opens. If the
sequence/export frame rate is higher than the recorded frame rate of any
generated media item, it shows a warning naming the regeneration need rather
than letting a 30 fps source silently repeat frames to fill a 60 fps export; the
warning is also available from the project AI-generation query and
`or project ai-generation`. Export itself never regenerates or edits the asset.

## A failed export names the refusal, not the encoder

A job that stops used to leave one trace: the message the encoder wrote, carried
through the job record and printed in the job centre. `the encoder refused the
frame: …` is written for whoever wrote the encoder, and it was all a person got —
the `error_code` beside it was always empty, because a job record had nowhere to
keep one.

A failure now carries the code its body chose. `EXPORT_MEDIA_DECODE_FAILED`,
`EXPORT_ENCODE_FAILED`, `EXPORT_PUBLISH_FAILED`, `EXPORT_DURATION_INVALID` and the
rest arrive at the surface as codes, and the app turns each into one sentence that
names a move: relink the clip, try another profile, choose another folder. The
engine's words are still in the record, for a bug report, and are no longer what a
person reads.

A body that reports only a message keeps no code. Inventing one would be naming a
refusal nobody made.

## A shutter that integrates a frame instead of sampling it

A camera does not record an instant: it gathers the light that arrives while its
shutter is open, which is why a fast pan smears and a fast subject streaks. A
computed frame sampled at one instant looks "too clean" beside that footage.

A sequence now carries an optional **shutter**, in ten-thousandths of one frame
interval (`ShutterInterval`, `0..=30 000`; `5000` is the 180° shutter a camera
person names). It is a SEQUENCE setting rather than a per-clip effect — a shutter
belongs to the camera the programme was shot on, so every frame of a delivery
integrates the same window — and it follows the frame rate and the canvas through
the same path: the validated command `timeline.sequence.set_shutter`, the
settings query, `or timeline set-shutter --basis-points N`, the inspector's
SHUTTER row, and `ProjectTimelineSequenceSettings.shutterBasisPoints` in the app.
A width past the bound is **refused** rather than clamped, because a narrowed
shutter makes the picture disagree with the value somebody asked for.

The hard part the matrix row named — "a decoder contract that survives cuts,
freezes and speed ramps" — does not exist in this design, because nothing is
blended after decoding. Each sample re-renders the **programme** at its own time,
through the renderer that already resolves cuts, holds, reverse, freeze and
non-unit playback rate per instant. The preview and the export call one function
(`render_integrated`), so the viewer cannot lie about the picture the file will
carry.

Four rules make the result something a person can predict:

- The window is **centred** on the frame's presentation time — half the shutter
  before it, half after — which is what a shutter does around the instant a frame
  is stamped with. A 180° shutter at 30 fps reads six instants at ±5/720 s,
  ±3/720 s and ±1/720 s. The count comes from the width (`ceil(bp × 12 / 10 000)`,
  floor two, one when closed) and is FIXED, not adaptive: same rule as the scene
  renderer's curve subdivision, because preview and export must agree by
  construction rather than by tolerance.
- The window is **intersected with the programme**: a sample before zero or past
  the content end is not taken. Inventing black outside the timeline would darken
  the first and last frame of every delivery.
- Samples are averaged **premultiplied by coverage** — `sum(colour × alpha) /
  sum(alpha)` with coverage a plain mean of alpha — so a pixel absent from one
  sample cannot pull the colour of a pixel present in another.
- The average is taken in the **compositor's own encoded space**, not in linear
  light. The layer shader blends `Rgba8Unorm` values, so a blurred edge
  integrated in linear light would read ~188 where the compositor's own
  antialiasing of the same edge reads 128. [ADR 0018](../adr/0018-integrating-a-frame-in-the-compositors-space.md)
  records the choice, the number and the change that would reverse it.

Cost is linear in the sample count — each sample is a whole render — which is why
the width is bounded at three frame intervals. A **closed** shutter takes one
sample and is byte-identical to the frame this build always rendered, so a
project that never sets one is unaffected; the lane asserts the bytes. The NV12
delivery path converts the finished average once (`RenderDevice::nv12_from_pixels`)
rather than averaging planes, because chroma is subsampled and a plane-wise mean
moves colour in a way an RGBA average does not.

What this is not: the directional streak on capability-matrix row 49 is still its
own effect (one frame smeared along one axis). A streak is a look; a shutter is an
exposure.

### Small canvases and the Media Foundation floor

Every candidate is probed at 64x64, which is enough to tell "this machine can
open this encoder" but not "this machine can open it for *this* frame". Measured
on the Windows 11 host (2026-11-09, `h264_mf`): a 128x128, 64x64 and 48x48 MP4
export succeeds, and a 32x32 export fails at encoder open with
`Generic error in an external library`. The probe alone therefore picked
`h264_mf` for a canvas it cannot encode, and the failure surfaced as
"this machine has no working H.264 encoder" — a false statement on a machine
that had just encoded three files.

`or_core::h264_canvas_floor` carries the measured floor (Media Foundation:
48x48) and `apply_canvas_floor` marks a candidate as not opening, with the
reason, when the export's canvas is below it. The plan then chooses an encoder
that can really encode this frame; if none remains, the error names the canvas
that was too small instead of claiming the machine has no encoder.

### Encoder, not a performance profile

Performance has one mode: Automatic. The export dialog names the encoder the
machine will open instead of offering tiers to pick, and the line says whether
an override pinned it:

- The plan is the first encoder that answered a probe on this boot, with the
  operating-system encoder (VideoToolbox, Media Foundation, VAAPI) ahead of a
  vendor one. Settings → Performance shows the same plan with a reason for each
  part of the job (render, composite, decode, encode).
- Quality, resolution and codec stay in this dialog: they choose the file, not
  the machine. The retired `recommended`, `maximum_performance`, `balanced` and
  `compatibility` names still parse and all resolve to the one mode, so an old
  script or settings file keeps working.
- When this build cannot measure the machine, the dialog says so and the export
  still starts with the default encoder.

An advanced encoder override wins over the profile. If the named encoder did not
open, the job falls back to one that did and records the reason; it does not fail
on the name. `or_core::hardware::plan_h264_encoding` owns the policy,
`or_media::probe_h264_encoders` supplies the facts, and the bridge exposes
`performance_report()` and `encoding_plan()`. The decision travels on
`ExportRequest::Start.performance`, so the writer resolves it once when the job
starts and nothing re-probes inside the frame loop. A profile is a preference,
not a promise: every profile still requires an encoder that opened here.

The export job reports the encoder it actually opened in its snapshot `detail`
line (`ProjectExportJobView.detail`), including the fallback reason when the
planned encoder could not be used. The receipt shown after a finished export
prints that line, so a person can see which path wrote the file without reading
the console, and a profile regression becomes visible in the app rather than
only in a benchmark.

### 10-bit is not always hardware

`ExportCapability.h264_10bit` answers "can this host encode 10-bit H.264 at
all", and it is true through a software fallback when the hardware encoder
has no 10-bit profile. `h264_10bit_hardware` (and `h265_10bit_hardware`) is the
stronger claim: the hardware encoder itself takes 10-bit. The Export dialog
warns when 10-bit is chosen on a codec whose hardware encoder lacks it — on the
Debian host's UHD 770, `h264_vaapi` has no `VAProfileH264High10`, so
`h264_vaapi` is excluded for a 10-bit job and `libx264` encodes it on the CPU
(about 1.5x slower than the hardware 8-bit path, and it also loses the GPU NV12
conversion). The job detail names the fallback in full ("h264_vaapi: no 10-bit
H.264 profile on this host — libx264 encodes 10-bit on the CPU …; use
H.265/HEVC 10-bit for GPU encoding (hevc_vaapi)"), and the queue row shows it
on two lines rather than the one-line `h264_vaapi: h26...` truncation. HEVC
Main10 is present in the same driver and `hevc_vaapi` runs it in hardware.

The quality preference reaches the hardware encoder too: a `Quality` export sets
the NVENC preset to `p5` and a `Speed` export to `p2`, so the choice trades time
for picture on the GPU instead of only changing the bitrate. Software encoding
keeps its own ladder (`x264` uses its defaults, VP9 uses the `cpu-used` table).

VAAPI is the Linux path for Intel and AMD devices. The writer builds the
`AVHWFrameContext` pool, attaches it to the encoder and uploads each composited
NV12 frame with `av_hwframe_transfer_data`, so a machine with
`/dev/dri/renderD128` and a VAAPI H.264 entrypoint encodes on the GPU. `libva`
stays a system library: the `.deb` declares it rather than bundling one driver
generation that would only match a single GPU family.

QSV and AMF are deliberately not listed. QSV needs the oneVPL dispatcher and, on
Linux, drives through the same VAAPI device, so VAAPI already covers Intel
there; AMF needs the AMD header SDK, and Media Foundation already reaches AMD
hardware on Windows. Both would add build dependencies without a test surface
the project can exercise, so they stay future work.

The Linux build links x264 because Linux has no operating-system H.264 encoder;
x264 is GPL-2.0-or-later, ships as `licenses/x264/COPYING` in the package, and
applies to that FFmpeg build only. See
[ADR 0011](../adr/0011-linux-delivery-encoder.md).

MOV, H.265/AV1 delivery and other hardware encoders remain future work gated on
licence, platform and build-configuration review. The package build enables only
the selected profile's muxer and encoders.

### Destination write, before any frame is rendered

A failed export used to surface as `Operation not permitted (os error 1)` — the
OS text for a folder the system refused, with nothing to act on. The writer
stages a hidden `.name.or-export-<pid>-<n>` directory beside the destination and
renames the finished file into place, so a folder that accepts the final file but
not a new directory is not a case the design needs to handle; a folder that
refuses both is now named:

- `or_media::check_export_destination` runs in the bridge's `start_export`
  before the job is queued. It rejects a directory, refuses a destination file it
  cannot open for writing without truncating it, and proves the parent accepts a
  new directory by creating and removing one. A refusal returns
  `EXPORT_DESTINATION_NOT_WRITABLE` with the folder path, so the dialog answers
  while it is still on screen instead of at the first frame.
- `describe_staging_failure` owns the wording for a permission refusal
  ("Choose a folder inside your home folder, such as Movies, or allow this app to
  write there in System Settings, then export again."), a missing folder, and
  anything else.
- The macOS save panel starts in `~/Movies`. Desktop, Documents and Downloads are
  withheld from an app until the owner allows it, and this build is ad-hoc signed
  so a rebuild can look like a new app to that decision; Movies needs no grant.
  The panel's return value grants nothing on its own — the app is not sandboxed,
  and folder access stays the system's to allow.
- A failure is repeated as a notice with a Dismiss action, because the top bar
  keeps one short line and drops its text entirely on a compact layout.

`scripts/ui_scenarios/export-blocked-destination.json` drives it: the scenario
flag `exportWriteDenied` hands the export a folder the runner made write-denied
(0500) and the journey waits for the folder-naming sentence and the remedy in the
live semantics tree. It is a macOS/Linux journey — `chmod` is the mechanism, so a
Windows run has no equivalent state to enter.

## Verification

`scripts/ui_scenarios/export-text.json` imports a clip, adds a title over it and
exports an MP4 through the real dialog, so the composited conversion, encoder
and job receipt are exercised together. It passes on macOS, Debian under Weston
with a real Intel GPU, and Windows in an interactive session.

## Behaviour

- Export captures one project revision and queues bounded background work with
  monotonic frame progress and cancellation.
- Progress carries a measured encode/export throughput (`JobProgress::fps`):
  `JobContext::report_progress` measures the accepted work units per second over
  a short window (~0.15 s minimum, reset every accepted tick), `None` until two
  ticks span it — so a preparing job never shows `0.0 fps`. The rate crosses the
  bridge as `progress_fps` on `ProjectExportJobView` and as `fps_now` on
  `ExportQueueItem`, the web surface adds `progress.fps` to `/api/export/status`
  (and `/api/export/queue` serializes the snapshot whole), and the app renders
  `42.5 fps` beside the frame count on the top-bar export badge (compact and
  desktop) and on the running row of the Export Status Queue — both Desktop App
  and Web Remote read the same `ProjectExportJob.progressFps`.
- Preview and export share the same timeline evaluation, renderer, text
  rasteriser and transform/effect path; resolution, quality and scheduling may
  differ.
- The H.264 profile is fed NV12 planes: the composited frame is
  converted on the GPU and read back as two planes, so no CPU colour conversion
  runs per frame. The lossless and VP9 profiles keep the packed RGBA path — and
  that readback is QUEUED rather than waited for, like the NV12 one always was:
  the copy is submitted and resolved on the writer thread a frame later, so the
  GPU's copy of one frame overlaps the next frame's decode and draw. Measured at
  1920×1080 on the Debian host's UHD 770, the wait this removes was 7.9 ms of a
  15.3 ms render; a real 120-frame FFV1 export went from 58.0–60.9 fps to
  68.6–79.6 fps and a VP9 export from 26.8 to 28.8–29.4 fps, with `framemd5`
  identical over every stream entry. The staging buffers are pooled per size, so a
  1080p delivery no longer allocates 8.3 MB per frame.
- The two readback layouts are held together by a test rather than by
  inspection: `crates/or_render/tests/preview_export_parity.rs` renders one
  snapshot twice, as RGBA for the viewer and as NV12 for the hardware encoder,
  decodes the planes back to RGB and compares pictures (PSNR, ink centroid, black
  level). Measured at 320×180: **62.60 dB** on Apple M5 via Metal and the same
  62.60 dB on Debian's Intel UHD 770 via Mesa, so the agreement is not one
  driver's accident; mutating the expected limited-range black level to full
  range drops it to 23.96 dB, which is the failure the lane exists to catch.
- A clip that covers the whole canvas with no effect, transition, transform,
  crop or text on top is decoded straight to NV12 at the output size, so that
  frame never becomes an RGBA texture or a readback: the decoder runs one
  `swscale` pass and the planes go to the encoder. Any rotation on the source
  falls back to the composited path.
- The VP9 profile runs with its own row threading: the encoder is told how many
  threads the host can feed (capped at sixteen) and `row-mt` is on, because
  libvpx otherwise encodes on a single thread and an eight or sixteen core host
  waited on one core.
- Rendering and writing are pipelined: a render thread keeps at most two frames
  ahead of the writer, so decode, GPU composite and readback overlap colour
  conversion and encoding instead of alternating with them. Both readback layouts
  are queued, so the render thread never waits on the GPU it just submitted to;
  a frame the writer abandons (a cancelled export) waits for its own submission
  and unmaps its buffer before the pool reuses it. Frames still reach
  the writer in index order and audio blocks are still written between them, so
  the file is the one a frame-at-a-time loop produces — same bytes, less wall
  time.
- Before the first frame, export decodes each timeline audio clip once into a
  timestamped in-memory cache. The writer then mixes from memory instead of
  reopening a decoder and polling for every video frame, which was the dominant
  cost on timelines with many short clips. The cache uses its own media budget,
  so a playing preview cannot starve it; the export pauses preview playback and
  releases its audio leases first. Timelines whose decoded audio exceeds the
  1 GB cache cap keep the streaming path rather than failing.
- The cache decodes with every usable core rather than a fixed four, sizes its
  in-flight budget from that worker count, and reserves each clip's estimated
  footprint before decoding so the workers cannot jointly overshoot the cap. A
  twelve-clip timeline went from 0.456 s to 0.158 s on the M5. See
  [export performance](../reference/export-performance.md) for the rows.
- Output is staged beside the destination and published only after streams and
  trailer complete. Cancellation, offline media or encode failure cleans staging,
  preserves an existing destination, and leaves a new destination absent.
- A lossy profile takes a quality preference: `quality` (the default) spends
  encoding time and bytes on a cleaner picture, `speed` takes the cheapest
  setting. The lossless profile ignores it because it has no rate control. The
  preference travels on `ExportRequest::Start` and defaults when an older client
  omits it. The export surface offers it as a row beside the profile, and the
  bridge takes it as an optional argument so an old caller keeps compiling.
- The chosen resolution is applied once to the output frame size; the project
  canvas and clip transforms are not rewritten by an export.
- The performance mode and an optional encoder name are optional fields on
  `ExportRequest::Start`. A client that omits them gets the candidate walk; a
  name that cannot open is a recorded fallback, not a failed request. Settings
  persists it in `editor-settings.json`.
- A directory destination is rejected before encoding starts.
- Export never mutates canonical project state or increments the revision.
- The export receipt names the produced file and offers Show in Finder.
- What the dialog offers is measured, not assumed: `ExportCapability.supports`
  filters the profile list, `preferredProfile` picks the default, and
  `ExportCapability.assumed()` keeps an export startable when the bridge cannot
  answer. A widget test mounts a build with no H.264 encoder and asserts the
  MP4 tile is absent, the caveat names the reason, and `Continue` still sends
  the WebM profile.

## Validation

An export is proven by an independent probe/playback of the actual file
(container, streams, duration, dimensions, expected frames), not by the export
job reporting success. See [operations/verification.md](../operations/verification.md).

On 2026-10-30 the reference 4:46 project (1920×1080, 30 fps, 8593 frames)
exported in 71 s with the audio cache and GPU NV12 path, versus 713 s (12.04
fps) before the cache; the MP4 probe read h264+aac, 286.433 s, and audio and
decoded video were bit-identical to the pre-NV12 export. Exporting with the
preview playing completed in 129 s; the pre-fix build failed immediately with
`runtime media budget exceeded`.

On 2026-11-04 the same 1080p NV12 path was measured on an Apple M5 (10 logical
cores, 8 GPU cores) with the export fixtures in `preview::desktop::export_pipeline_tests`
(`OR_BENCH_SOURCE`, `OR_BENCH_FRAMES`, `OR_BENCH_TEXT`, release build,
`DYLD_FALLBACK_LIBRARY_PATH` set to the pinned FFmpeg prefix):

- 1080p source → 1080p MP4, 300 frames: **1.3 s, 227–231 fps** across repeated runs.
- 4K source → 1080p MP4, 150 frames: **2.7 s, 54.9 fps**.
- 1080p source + one text clip → 1080p MP4, 300 frames: **4.0–4.2 s, 72–75 fps**.
- Ceiling rows on the same host: VideoToolbox H.264 blank frames 3.55 ms/frame
  (279.8 fps), NV12 decode 1.48 ms/frame (674.8 fps).

These are synthetic fixtures, not a full project export, and they describe this
host only. What they establish is where the pipeline is bound: a single-video
export is limited by the hardware encoder, so adding render threads or extra
cores does not move it, while a composited export is limited by the per-frame
GPU upload and readback. Two measured dead ends are recorded here so they are
not retried: concurrent render lanes do not scale (one shared `wgpu` device
serialises every frame at `poll(PollType::Wait)`; 2 and 4 lanes measured slower
than one), and the VideoToolbox `prio_speed`/`realtime` options leave throughput
unchanged or halve it.

`scripts/ui_scenarios/export-encode.json` drives the dialog + a real encode and
waits for `Export complete`; the produced file lands in
`apps/or_app/build/ui-harness/artifacts/replacements/export.mp4`. On 2026-10-29
`ffprobe` from the packaged app read it as **h264 32x24, 15 frames, aac, 0.512 s,
2639 bytes** — matching the fixture, so the lane is checked by a probe and not
by the job's own success flag. `python3 scripts/or_export_probe.py` repeats that
probe (finds the newest artifact, uses the packaged `ffprobe`, fails unless it
sees h264 + aac with positive duration and size, and fails when the video
stream's frame count does not cover the container duration — a job can report
success and still write a short clip).

## CLI and agent surface

`or export start --attach ENDPOINT.json --destination PATH` enqueues the same job
the Export dialog starts — same profiles, quality, short side and validation.
`--attach` takes the **endpoint descriptor** of a running project host (the file
the app writes under its support directory, or the one `or session serve
--descriptor` writes), not a project file; passing a project answers `local IPC
endpoint descriptor is invalid`. The host that answers must own an export
runtime: the desktop app does, and so does `or session serve`, which starts the
app's own runtimes in the CLI process through `or_app_bridge::host_handlers()`
(measured on this Debian host on 2026-12-13: a headless `session serve` plus
`export start --attach` wrote 68 frames at 320x180 as FFV1/PCM in 513 ms, and an
independent `ffprobe` read back 68 frames, 2.266 s, FFV1 + pcm_s16le, from a debug
build). No app has to be open, which is what makes a delivery reachable to an
agent that edits headlessly. The destination extension selects the
container (`.mp4`, `.webm`, `.mkv`); an optional `--profile` must agree with it
and the path must be absolute. The
command waits for the terminal state; `--no-wait` returns the queued job. `or export
status --job ID` and `or export cancel --job ID` poll or stop it. Because the
queue is shared, a job the user started in the app can be polled by id. The
workspace guide is `docs/export-and-delivery.md`.

## Interchange

SRT/WebVTT subtitles are supported. `or captions export --out FILE.srt|.vtt`
collects every caption clip in start order with the same encoder the app uses.

### OpenTimelineIO

`crates/or_core/src/otio.rs` reads and writes OTIO as plain JSON: a
`Timeline.1` whose `tracks` is a `Stack.1` of `Track.1`s, with `Gap.1` children
where the project has a hole, `Clip.2` children for media, and an
`ExternalReference.1` whose `target_url` is the media item's own `file:` URI.
Nothing is spawned and no Python is involved — the document that OR holds is
walked directly, so the format works on a host with no OTIO installation.

It is an interchange format, never a second project format: a project opens from
`.orproj` and OTIO is written beside it.

- `or project export-otio --file PATH --out FILE.otio` writes the programme
  timeline. The command reports the clips it wrote, the holes it needed and
  **every clip OTIO cannot carry** — text, captions and compound clips leave a
  hole of their own duration and are named in the report, so a title track never
  disappears silently inside another editor.
- `or project import-otio --file PATH --from FILE.otio` adds the document's
  tracks and clips. A reference that names a file on this host is imported into
  the library first; one that names nothing is reported as unresolved and its
  clip is skipped rather than placed against the wrong reel. A file that exists
  but cannot play on the track the timeline names — a sound file on a Video
  track, say — is reported as `mismatched` and its clip skipped, and a track
  whose every clip is skipped is not created empty.

Both verbs are also in the app. **File → Export Timeline as OTIO…** (and the command
palette's item of the same name) asks the host to convert the open cut; a window
writes `<project name>.otio` beside the project, a browser downloads the text, and
the notice names the clips OTIO could not carry. **File → Import Timeline from
OTIO…** (same palette item) asks for a timeline file, adds its tracks and clips
through the bridge, imports the media the references name, and reports the counts
plus any unresolved or mismatched references. The served Web page has both directions:
import asks for a host `.otio` path, calls the host importer and adds the same tracks
and clips; the conversion and reference resolution stay on the host.

OTIO has no speed, no direction and no freeze, so a clip that does not play its
source one-for-one is written with the **source span it really reads** and its
timeline duration in `metadata.or`; reading it back restores both. The round trip
is held by a lane that exports a two-clip cut, imports it into an empty project
and requires the second export to be byte-identical to the first
(`crates/or_cli/tests/otio_round_trip.rs`), and by unit lanes over the document
shapes (`crates/or_core/tests/otio_interchange.rs`): contiguous tape, gaps,
source ranges, a slow clip, an unexportable title, a foreign document with
nested stacks and a missing reference, and the refusal codes.

Lottie 1.0/dotLottie 2.0 remain bounded motion interchange (`or motion
from-lottie`); EDL/XML are future. Importers do not execute expressions or fetch
remote assets.

## Related

- [architecture/media-pipeline.md](../architecture/media-pipeline.md)
- [specs/features/export/spec.md](../specs/features/export/spec.md) — the normative contract this document describes
- [specs/components/encoder/spec.md](../specs/components/encoder/spec.md) — the writer's requirements
- [text-captions.md](text-captions.md)
- [reference/security-licensing.md](../reference/security-licensing.md) — codec obligations
