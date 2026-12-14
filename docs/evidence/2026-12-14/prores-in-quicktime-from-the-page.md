# ProRes in QuickTime, exported from a page

Page probe and file measurement, 2026-12-14, Demo at revision 46, host on
`http://127.0.0.1:8737/`, Chromium 1920×1200 (Playwright from the npx cache),
semantics enabled through `flt-semantics-placeholder`.

`Control+E` opened the export sheet, **Advanced settings** showed the Format rows,
the probe clicked the new **ProRes (QuickTime)** row and then the sheet's action
button. The host wrote `/home/huou07/or-demo/Demo.mov`: 300 frames at 1920×1080,
10.000 s, 41 394 703 bytes. `ffprobe` on that file:

```
codec_name=prores      codec_type=video  pix_fmt=yuv422p10le  1920x1080  30/1
codec_name=pcm_s16le   codec_type=audio  sample_rate=48000
format_name=mov,mp4,m4a,3gp,3g2,mj2     duration=10.000000
```

That is the profile's whole contract: intra-only 10-bit 4:2:2 pictures and
uncompressed stereo PCM in one QuickTime file, produced by the same export sheet
the window uses.

## What had to change, and the test that lied first

The profile alone was not enough. The first page attempt answered
`linked FFmpeg has no ProRes encoder`, and the cause was the packaged FFmpeg
build: its `--disable-everything` allowlist names every encoder it carries, and
`prores` was not among them. The shared allowlist
(`FFMPEG_EXPORT_CONFIGURE_ARGS`) now names it, and
`scripts/build_linux_ffmpeg.sh` fails the build when
`CONFIG_PRORES_ENCODER` did not configure — the same rule the H.264 encoders
follow. The FFmpeg install was rebuilt from source and the export then wrote the
file above.

The first Rust test for this profile **passed while writing nothing**: its
`Err` arm printed "skipping: this FFmpeg build carries no ProRes encoder" and
returned, and the test binary counts that as a pass. It was only noticed when the
in-process capability probe said `encoder=false` while the integration test was
green. The test now runs the encoder path on this host (no skip line in
`--nocapture`), and the capability report and the writer look up the same name,
so the dialog can only offer a format the writer can open.
