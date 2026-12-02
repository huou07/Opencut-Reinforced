# A Rive shot that reaches the file

**Date:** 2026-12-02
**Question:** the Rive row claims the workflow runs. Has anyone driven the WHOLE path — a `.riv`
file, through the companion, onto a timeline, out through the encoder — and looked at the
delivered frames?

The parts were proven separately: the companion rendered six frames on three hosts
(`docs/evidence/2026-12-01/a-rive-that-draws-on-windows.md`), a scene node drew a frame sequence
(ADR 0026), and the CLI/panel surfaces were exercised. Nothing had walked the seam between them.

## Driven on macOS, through the shipped verbs only

    or tools check rive
      rive: ready 0.1.830 — Rive renderer is installed in OR's companion folder: ...

    or tools start rive --input .../additive_blendmode_test.riv --json
      rive-render .../additive_blendmode_test.riv .../rive-1796180746258 90 30 1280 720
      OR_EXIT=0
      → out/rive-1796180746258.webm, 14 274 bytes

    or media add --project p.orproj --source .../rive-1796180746258.webm
    or timeline add-track --project p.orproj --kind video
    or timeline insert-clip --project p.orproj --track T --media M --at 0/1 --duration 3/1
    or timeline set-frame-rate --project p.orproj --rate 30/1
    or session serve --file p.orproj --descriptor s.json
    or export start --attach s.json --destination out.webm --profile webm
      Exported to /tmp/rt/out.webm as job 6082a7e0-...

## What the file holds

    $ ffprobe -count_frames out.webm
    codec_name=vp9
    width=1280
    height=720
    nb_read_frames=90

    $ ffmpeg -i out.webm -vf "select=eq(n,45)" -frames:v 1 -pix_fmt rgb24 -
    2764800 bytes, 503 distinct colours

2 764 800 bytes is exactly 1280 × 720 × 3, so frame 45 is a full frame and not padding; 503 distinct
colours say it carries a picture rather than a flat fill. 90 frames at 30 fps is the three seconds
the clip was placed for.

## The three refusals on the way, all correct

Driving it by hand surfaced three shapes I got wrong, each answered with a sentence that named the
right thing:

- `media add` twice for one file → `media source already exists in the project`.
- `export start --project` → `unknown option: --project; this action takes --attach, --destination,
  ...` — the sentence added earlier today (`c5e7e760`). Without it the next attempt would have been
  a guess.
- A scene-file path in the wrong place → refused by path.

Also two answer SHAPES I had to read rather than guess: `media list` answers under `media_page`
with items keyed `id` (not `media_id`), and `timeline add-track` answers `{command, track_id}`
rather than the change set my first attempt assumed. Neither is a defect; both are worth knowing.

## What this does NOT claim

- **The full path is proven on macOS only.** Linux rendered 90 frames from the same `.riv` earlier
  today and Windows rendered six, so the companion half is proven on all three; the export half of
  THIS journey was not run there. `or_app_bridge` and `or_render` are the same code on all three,
  but that is an argument, not a measurement.
- The artboard and state machine were the defaults. A four-artboard file and the choice dialog were
  verified separately (`8e8b9eb1`), not through this export.
- Rive is not a timeline NODE — the companion produces a rendered FILE, which is what the clip holds
  (ADR 0026). A `.riv` that must respond to a timeline scrub in real time is not this.
- Nothing here measures speed. The render was 0.47 s of stitching after the companion's own pass,
  which is a property of this 90-frame 720p fixture and not a budget row.
