# Media and import

Scope: getting a file into the project library, finding the id the timeline
commands take, and keeping sources findable. The library is project state;
importing is a project mutation and is saved like any other edit.

## Missing assets

The library holds only what was imported into this project. If the user names a
track, image or video that is not in `media list` and did not give an absolute
path, stop and ask for the path or selection. Do not synthesize a replacement
track or draw programmatic art in its place without permission, and do not scan
the whole home directory.

## Order of operations

1. `tools/or media list --attach project.json --json` — check whether the file is
   already imported. The list is paged: pass `--offset` while the page reports
   more items.
2. `tools/or media add --attach project.json --source PATH --json` — import an
   **absolute** path. The result carries the new media id and its metadata.
   Audio-only files are copied into the project's `media/` folder and saved as
   relative `project_file` sources; pass `[--source-url URL] [--author TEXT]
   [--license TEXT] [--attribution TEXT]` to record non-catalogue credit. Other
   media kinds keep their source path.
3. Place it with `timeline insert-clip` (see
   [timeline-editing.md](timeline-editing.md)); use the duration from this result.
4. `tools/or project save --attach project.json --json` after the edit, unless the
   user asked to review first.

## Verbs

| Command | Use |
|---|---|
| `media probe --file PATH` | Read one file's metadata without a project or an app session. |
| `media list [--offset N] [--limit N]` | Read the library page by page. |
| `media get --id MEDIA_ID` | Read one item by id with its source path, duration, dimensions and audio details. |
| `media add --source PATH` | Import one absolute path; returns the new media id and metadata. Audio becomes project-owned; `--source-url/--author/--license/--attribution` record credit. |
| `media relink --id MEDIA_ID --source PATH` | Point an existing item at a new source under the same `MediaId`; undoable, and timeline references survive. Audio replacements are copied into the project and keep credit unless `--asset` or credit flags restate it. |
| `media remove --id MEDIA_ID` | Remove a library entry; refused while a clip references it. |
| `media clean-audio --source PATH --out PATH [--noise-floor-db N] [--reduction N]` | Noise reduction that reads one file and writes another. Nothing in the project changes until the result is imported; see [audio-prep.md](audio-prep.md). |

## What can be imported

- Containers: Matroska and WebM; MOV/MP4/M4V/M4A/3GP/3G2; WAV, MP3, OGG, FLAC,
  AIFF, AVI; single PNG, JPEG and WebP stills. GIF and TIFF are refused by design.
- Codecs in the shared profile: H.264, HEVC, VP9, AV1, VP8, FFV1, ProRes, MJPEG,
  MPEG-4 and similar video; AAC, Opus, Vorbis, FLAC, ALAC, AC-3/E-AC-3 and PCM
  audio. Being in the list is not a promise that this host can decode it.
- Import proves a decode of the first video frame. A codec outside the profile is
  refused as `UNSUPPORTED_CODEC`; a codec whose decoder exists but cannot run here
  is refused as `DECODE_UNAVAILABLE` with the reason. `DECODE_UNAVAILABLE` is the
  one to expect on Apple silicon for AV1. See
  [capability-and-setup.md](capability-and-setup.md) for the codes and the fix to
  give the user.
- A file must exist and be readable when `media add` runs. Audio-only files are
  copied into the project's `media/` folder, stored as a relative `project_file`
  and packaged in the Authoring Bundle, so a copied `.orproj` restores them on
  open. Video, image and other media keep an external source path; the library
  records that path, not a copy.
- Importing the same path twice is allowed; use the id the new call returns.
- An unsupported file is reported as unsupported, not corrupt. A probe that the
  packaged `ffprobe` cannot complete falls back to the libavformat the app links,
  and the identical matrix is applied.

## Paths

- `--source` must be absolute. The workspace sits outside the project, so a path
  relative to the project is not automatically correct.
- Files the agent downloaded or wrote live under `work/`; keep them there and pass
  that absolute path.
- Audio is copied on import, so moving or deleting the original WAV/MP3/FLAC after
  `media add` does not break the project. Non-audio sources must stay in place: if
  one moves, relink it with `media relink`; do not import it again unless the user
  wants a second copy.
- `media remove` removes a library entry; it does not delete a project-owned media
  file or an external source file.

## Reading metadata

`media list` returns ids, source paths, duration, dimensions and audio details.
Use the returned duration when a clip needs a length; do not round it into a
different time base. `media probe` answers the same questions for a file that is
not in the project yet and needs the packaged FFmpeg helper; if that helper is
missing, the command reports a helper error and the app still imports the file.
`project summary` reports the project revision; `session describe` adds the
`dirty` save state.
