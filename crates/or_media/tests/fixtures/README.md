# Media test fixtures

`big_buck_bunny_1080p_h264_aac.mp4` contains a half-second stream-copy excerpt
of Big Buck Bunny (2008) video, © Blender Foundation / www.bigbuckbunny.org,
licensed under Creative Commons Attribution 3.0. The source rendition is the
30-second 1080p H.264 test file at the immutable
[`video-media-samples` revision `997cb58f16bc3433652506910734be75bc64d768`](https://github.com/chthomos/video-media-samples/tree/997cb58f16bc3433652506910734be75bc64d768).
The source file's Git blob is `cfbd184a4b6a26dcbbbfe571cdeb87600d358d68`.
The upstream repository records the film's attribution and license in its
[fixture license file](https://github.com/chthomos/video-media-samples/blob/997cb58f16bc3433652506910734be75bc64d768/LICENSE.md).
The source soundtrack was removed because its separate
[release](https://freemusicarchive.org/music/Jan_Morgenstern/Big_Buck_Bunny)
is noncommercial/no-derivatives. The fixture's 5.1 AAC track is generated
silence, used only to exercise stream decode and surround-to-stereo downmix.
The fixture has 1920×1080 H.264 video at 24 fps and 5.1 AAC audio at 48 kHz.
Its SHA-256 is `7b88ad19dc59986f59a59033e3d7a51d16d5cb3e454796ae6556c61e642b057a`.

`long720_h264_aac.mp4` is generated on a development machine, not
downloaded: `ffmpeg -f lavfi -i testsrc2=size=1280x720:rate=24:duration=6 \
-f lavfi -i sine=frequency=440:sample_rate=48000:duration=6 -c:v libx264 \
-preset veryfast -crf 30 -pix_fmt yuv420p -c:a aac -b:a 64k -movflags \
+faststart`. The pattern and tone carry no third-party authorship, so the file
needs no attribution. It exists so `scripts/ui_scenarios/export-long.json` can
run on any machine instead of a hand-made `/tmp/long720.mp4`, and it has
1280x720 H.264 at 24 fps with stereo AAC at 48 kHz. Its SHA-256 is
`4aead26118183d24eeae903c6bb12480df2e5bcfa16b94d645434f33c48c5aef`.

`or-fallback-tiny.mov` is generated the same way, for the import scenario that
exercises a QuickTime container: `ffmpeg -f lavfi -i
testsrc2=size=320x180:rate=24:duration=1 -f lavfi -i
sine=frequency=440:sample_rate=48000:duration=1 -c:v libx264 -preset veryfast
-crf 32 -pix_fmt yuv420p -c:a aac -b:a 64k`, with SHA-256
`1affb48caf7a0248679a19726b5beb9c1f235c1935dcdd009cfe41480298ad62`.

`or-av1-refused.mkv` is a one-second AV1 sample (`ffmpeg -f lavfi -i
testsrc2=size=320x180:rate=24:duration=1 -c:v libsvtav1 -preset 12 -crf 50`,
SHA-256 `d7c5c9a52074c18880d2cf6539f5f600a266771ede3d6bc124fe07992a13e089`). It
exists to prove the import gate refuses a codec this build cannot decode instead
of admitting a clip that would not play; on a host that can decode AV1 the
scenario's expectation would need revisiting.

`or-ffv1-empty-audio.mkv` is the shape an agent renderer wrote that broke
exports: one second of FFV1 at 64x64 with a `pcm_s16le` audio stream that
declares a duration and carries **no audio packets**. Generated with
`ffmpeg -f lavfi -i color=c=red:s=64x64:r=10:d=1 -f lavfi -i
anullsrc=r=48000:cl=stereo -map 0:v -map 1:a -c:v ffv1 -c:a pcm_s16le -af
"atrim=0:0"`, SHA-256 `26f20eb001a9e663dfc052aa6317a3cac338c28dc4b101b2a25b8c7ca0b4cb46` (2,309 bytes). Matroska indexes keyframes only, so
a seek aimed at stream 1 fails outright and FFmpeg renders that bare failure as
"Operation not permitted"; the file keeps that regression covered.

The packaged desktop product journey fetches the same 30-second source MP4
from the immutable upstream revision above and verifies its size
(`22718509` bytes) and SHA-256
`07b756a4c7b481829776645c153167ca14c9df802ddbea7dffda3d817aa5261a` before
use. The journey remuxes only its H.264 video with the fixture's generated
silent AAC track into Matroska; the downloaded original soundtrack is never
used, and the source MP4 is not committed or shipped with OR.

`phone_portrait_90_h264_aac.mp4` is a one-second stream-copy excerpt of the
Samsung Galaxy S9 H.264/AAC portrait-orientation sample in the CC0
[`shotstack/test-media` repository](https://github.com/shotstack/test-media/tree/b790a2b72325feecd189291c52663ed8123b1839/orientation).
The selected source is `h1920_w1080_f30_a9-16_r90.mp4`, Git blob
`b66d197c4a92dc1300fc035bc82b81c50eee1be1`. The excerpt was made with
`-noautorotate` and stream copy, retaining its 90-degree display matrix while
stripping global metadata, including device location. It contains 1920×1080
H.264 video and stereo 48 kHz AAC; SHA-256 is
`9e7618482872476a801271b847bedfca1cbf1722b0f7717415c52c960f2d7811`.

`cc0_music_excerpt.mp3` is a three-second stream-copy excerpt of “Try me!” by
iamoneabe, downloaded from [OpenGameArt](https://opengameart.org/content/try-me)
under CC0 / public domain. The source file SHA-256 is
`9dd9c59a16cfc9a6c991c56448c5f33ed1af79f8720dc0c5e91166fded95e4b5`; the
excerpt SHA-256 is
`812b747914fccbf1c59909954b92baec87ecec272223d5898f49e9661acc9f9d`. A
generated 64×64 PNG cover image is embedded as an ID3 attached-picture stream
to verify that desktop and SAF probing keep it out of the editable timeline.
The fixture retains 44.1 kHz stereo MP3 audio and is used for import, decode,
and packaged Android SAF/audio-playback acceptance.

`tiny_still.png`, `tiny_still.jpg`, and `tiny_still.webp` are 16×16 lossless or
high-quality encodings of the generated FFmpeg `testsrc2` pattern. They contain
no third-party media and exercise PNG, JPEG, and WebP import, probing, decoding,
and the packaged helper profile. SHA-256 values are `9aa69e7a7d64614c336f1c8d3f5fbd6b0f92987a780e8ad29e87ce2b8b27cb43`,
`62e0075e9962ffd61ae10fa5c28467aaae8d290e4f2681a8ba53cb8134b8ecee`, and
`9b596d8df41b18cd21c5e39ead637e75382810583f44a59ad4233a6ec741c6af`, respectively.
`tiny_still.tiff` and `tiny_still.exr` are 16×16 flat-colour stills generated by
the same tool from `color=c=blue` (rgb24, 1002 bytes) and `color=c=orange`
(rgb48le, 3720 bytes); they contain no third-party media and exercise TIFF and
OpenEXR import, probing and decoding. SHA-256 values are
`011af5e86907775e89e4ccc52a0818602e9a2b7656e9e11b23acb9ff5d3c9307` and
`e7b17e52df046ff6e06bd19ff5ceb84d90f845f05908057e9fea23ee0c4b33ff`,
respectively.

The remaining tiny fixtures are generated specifically for deterministic
correctness tests and contain no third-party media.
`tiny_offset.mkv` combines `tiny.wav` with a one-second generated test-pattern
video and moves the PCM audio stream 250 ms later while keeping the media
timeline origin at zero. It verifies transcription handoff preserves a real
audio stream offset as leading silence. SHA-256:
`8ffe039d7cd3b44b5582af31b655e16d258e70f988a86cc0e446181b02bd57cc`.
`tiny_gap.mkv` uses the same generated video and PCM source, dropping real
audio packets from the middle while retaining source PTS. It verifies a
forward timestamp gap becomes silence. SHA-256:
`858c4abe961b68b6960c7fe230bc7f8f1caf6701eab293a5bc6998c2dd9c69fe`.

`or-colour-tagged.mp4`, `or-colour-untagged.mp4` and `or-colour-unspecified.mp4`
are generated on a development machine and carry no third-party authorship: a
128×128 four-quadrant picture (`#C85A28`, `#28A05A`, `#5A5AC8`, `#E0E0E0`) at
`-qp 0` so the YUV planes are lossless.

```
ffmpeg -f lavfi -i color=c=0xC85A28:s=64x64:d=1 -f lavfi -i color=c=0x28A05A:s=64x64:d=1 \
       -f lavfi -i color=c=0x5A5AC8:s=64x64:d=1 -f lavfi -i color=c=0xE0E0E0:s=64x64:d=1 \
       -filter_complex "[0][1]hstack[top];[2][3]hstack[bottom];[top][bottom]vstack,format=rgb24" \
       -frames:v 1 quad.png
# tagged: declares BT.709 in the bitstream and in the container
ffmpeg -loop 1 -i quad.png -frames:v 1 -vf "scale=out_color_matrix=bt709:out_range=tv" \
       -c:v libx264 -qp 0 -pix_fmt yuv420p -colorspace bt709 -color_primaries bt709 \
       -color_trc bt709 -color_range tv or-colour-tagged.mp4
# untagged: the same picture, converted with BT.601 and declared as such
ffmpeg -loop 1 -i quad.png -frames:v 1 -vf "scale=out_color_matrix=bt601:out_range=tv" \
       -c:v libx264 -qp 0 -pix_fmt yuv420p -colorspace bt470bg -color_primaries bt470bg \
       -color_trc bt709 -color_range tv or-colour-untagged.mp4
# unspecified: the same planes as the untagged file with the matrix coefficient erased
ffmpeg -loop 1 -i quad.png -frames:v 1 -vf "scale=out_color_matrix=bt601:out_range=tv" \
       -c:v libx264 -qp 0 -pix_fmt yuv420p \
       -bsf:v h264_metadata=colour_primaries=2:transfer_characteristics=2:matrix_coefficients=2 \
       or-colour-unspecified.mp4
```

The four quadrant colours as ffmpeg's own decoder reports them are
`[[197, 87, 40], [39, 159, 88], [87, 87, 197], [223, 223, 223]]` for the tagged
file and `[[197, 86, 38], [38, 159, 88], [88, 88, 197], [223, 223, 223]]` for
the other two. They exist so a lane can prove the decoder reads a file's colour
matrix instead of applying BT.601 to everything; the two matrices differ by 10
counts of red on the first quadrant, which is far more than rounding.
Their SHA-256 hashes are `99f0709ca7f08d867b6f3c38fe67839c77e45a7888742b19a087b53e5f462384`,
`3a5a59c1a87234538514e6e533ea89f1be387832c4bce5feeae7195b52312306` and
`e0d016da671670754ddb73d0121e71270afa9b74c09f1977ecaf57a15a4c065e`.
