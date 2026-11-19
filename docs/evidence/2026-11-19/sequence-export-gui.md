# A PNG sequence from the app — the profile a GUI could not reach

**Date:** 2026-11-19
**Revision:** the pitch-shift slice onward (`2b265d48` .. this commit)
**Host:** macOS M5 (10 cores)

## The gap

The engine could already write a PNG sequence, and the CLI could ask for one:
`or_media::PngSequenceExportWriter` (18 000 frames in 72.2 s), `ExportProfile::PngSequence`,
`export_png_sequence` in the bridge, `or export start --destination frames.png`.
A widget lane even asserted five rows in the export dialog.

What no test could see is that **the app's export path could not select it**.
`ProjectHostHandle::start_export` derived the profile from the destination's
extension:

```rust
let profile = std::path::Path::new(&destination)
    .extension()
    … "mkv" | "webm" | "mp4" | "wav" => …
```

A sequence writes a **folder**, and a folder has no extension. So the one format
whose destination is a directory was the one format the extension rule could
never name, and the Dart enum — four values, no `pngSequence` — meant the GUI
never offered it either. The capability existed in three places and reached the
person in none.

## The fix, in three parts

1. **The host accepts a profile by name.** `start_export` gained an optional
   `profile: Option<String>`; when it is present the name decides and the
   extension is only checked for contradiction. An unknown name is refused with
   `INVALID_EXPORT_PROFILE` rather than falling back to the extension, because a
   caller that asked for a sequence and got an MP4 would report success for a
   file nobody wanted.
2. **A sequence is checked as a folder.** `or_media::check_sequence_destination`
   asks the question a sequence actually asks: the destination must be a
   nonexistent-or-empty folder whose PARENT accepts a new directory. Asking the
   file question of a folder refuses every sequence; asking this question of a
   file would answer yes and fail on the first frame.
3. **The GUI offers it and names it.** `ExportProfile.pngSequence`, an
   `_ExportIntent.sequence` tile ("Image sequence"), a folder chooser instead of
   a save panel, and `profile: choice.profile.wireName` on every export start.

## The disagreement the CLI had with itself

Once the app could ask, the CLI was asked to do the same thing and refused:

```
$ or export start --attach p.orproj --destination /tmp/episode-frames --profile png
{ "error": { "code": "INVALID_ARGUMENTS",
  "message": "--destination must end in .mp4, .webm, .mkv, or .wav, or be a folder
              ending in .png for a sequence; the extension selects the profile" } }
```

The GUI suggested `episode-frames`; the CLI demanded a folder ending in `.png`.
Two rules about one destination means a format is reachable from one surface and
not the other, and the surface that refused it was the one an agent drives. The
decision moved into `fn resolve_export_profile(json, named, destination)`, a pure
function, so the rule is testable without running an export: a named profile wins,
an extension alone still selects, a contradiction is refused unless the profile
writes a directory.

## Measured

A real 12-frame run through the production path (`export_project_benchmark` with
`OR_PROJECT_BENCH_PROFILE=png`, the 10-minute 17.orproj at a 240 px short side):

```
OR_EXPORT_PROJECT out=426x240 frames=12 profile=PngSequence bytes=156751 seconds=7.344 fps=1.6
```

and the folder it published:

```
frame_000001.png … frame_000012.png   (12 files, no staging folder left)
IHDR 426x240 bit depth 8, colour type 6   ← 8-bit RGBA, alpha intact
```

## The benchmark was broken too

The first run of that benchmark FAILED with

```
the export succeeded: "the image sequence folder is not empty; choose a new folder
so the frames are not mixed with an older export"
```

The bench prepared its destination with `remove_file` and left the previous run's
sequence DIRECTORY in place — so the row was measuring a refusal, not an encode.
It now uses `remove_dir_all` for a directory-writing profile, and sums the frames
for `bytes` instead of stat-ing a file that does not exist. A benchmark that
cannot run is worse than no benchmark: it reported a number for a pipeline it had
not exercised.

## What this is not

- No TIFF or EXR: neither encoder is in the pinned build.
- No audio: a sequence is pictures alone, which the summary and the file say.
- No resumable or region-limited sequence, and no per-frame quality choice (PNG
  is lossless by construction).
- On Android the format is refused rather than half-supported: SAF publishes
  DOCUMENTS, and a sequence is a folder. A refusal that says so is better than a
  corrupt folder nobody can open.
