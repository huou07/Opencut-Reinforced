# Which program answered `export formats`

Date: 2026-11-19. Host: macOS (Apple M5, Homebrew `ffmpeg` on `PATH`). Revision: the
provenance slice.

## The defect

`or export formats` printed, on this host:

```
video_encoders: ffv1 h263 h264_videotoolbox libsvtav1 libvpx-vp9 libx264 mpeg4 png prores_ks tiff
audio_encoders: aac flac libmp3lame libopus pcm_s16le pcm_s24le
```

The packaged build carries none of `libx264`, `libsvtav1`, `prores_ks`, `tiff`, `flac` or
`libmp3lame` — it is configured `--disable-everything` with a whitelist, which the earlier
runtime audit recorded. The rows were not wrong about the program they described; they were
wrong about WHICH program that was. With no packaged FFmpeg beside the binary,
`resolve_helper_executable` falls through to a bare `ffmpeg` for a `PATH` lookup — correct
for an unpackaged development run, and the wrong thing for a report titled "what this build
can write". The export writer does not use that program at all: it links its own FFmpeg at
build time through `ffmpeg-the-third`.

Asked directly with its libraries on the loader path, the packaged build answers:

```
video: ffv1 h263 h264_videotoolbox libvpx-vp9 mpeg4 png
audio: aac libopus pcm_s16le
muxers: image2 image2pipe matroska mov mp4 wav webm
```

That is the table the earlier runtime audit recorded, and the table a report about this
product must show.

## The fix

`or_core::HelperProvenance { Override, Packaged, Path }` and `helper_provenance(...)`: the
same rule `resolve_helper_executable` uses, separable, so it is testable with no filesystem
and no environment. `describe_ffmpeg_build` carries it on `FfmpegBuildCapabilities`, and
`or export formats` reports `provenance` and `packaged` at `schema_version: 2` with a
`caution` string stating, in the report itself, that these rows describe a different build.

The three cases are distinguished on purpose: a `PATH` answer warns that the rows are a hint
about a packaged release; an `OR_FFMPEG_PATH` answer says the program was named explicitly
and that nothing here can prove what a release ships; a packaged sibling says nothing,
because there is nothing to warn about. An EMPTY override is not an override — the
provenance rule has to agree with `resolve_helper_executable`, which already filters it.

## Proof

- `crates/or_core/src/media_helpers.rs::the_provenance_names_where_the_helper_came_from` —
  **proven red** by making `is_packaged()` return `true` for every variant:
  `a PATH answer must never be reported as packaged`.
- `::an_empty_override_is_not_an_override`.
- `crates/or_cli/tests/commands.rs::export_formats_says_which_program_answered_and_warns_when_it_is_not_the_packaged_one`
  — asserts `packaged` agrees with `provenance` and that a non-packaged answer carries a
  caution containing "export writer links".
- `crates/or_cli/tests/semantic_cli.rs::export_formats_reports_what_the_ffmpeg_helper_actually_says`
  now asserts `schema_version: 2` and `provenance: "override"` for the helper it names
  through `OR_FFMPEG_PATH`.

## What this is not

- It does not make a development build pack FFmpeg beside its binary. A `make install`-style
  staging step that copies the helper is a packaging task, and `docs/platforms` owns it.
- It does not reconcile the CLI probe with the LINKED writer. The writer reports its own
  capability through `or_media::describe_export_capability`, which is what the export dialog
  reads; the two agree today because both were checked against the same packaged build, but
  nothing forces them to, and a `PATH` answer is exactly the case where they diverge.
- The `caution` string is not machine-readable. A caller wanting to gate on this should read
  `packaged`, which is.
