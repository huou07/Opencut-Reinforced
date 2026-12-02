# An export that ate its own source

**Date:** 2026-12-02
**Defect:** an export REPLACES its destination. When that destination is a picture or a sound the
project is reading, the export succeeds and the project loses its source.

## How it surfaced

I was testing the opposite: whether a cancelled export damages the file it replaces. It does not —
the writer stages into a temporary file and renames, so an interrupted render leaves the old delivery
alone (watched the inode change only on success).

Then I asked the neighbouring question: *what if the destination is a file the PROJECT is using?*

    $ cp bench1080.mp4 /tmp/dn/clip.webm
    $ or media add --project p.orproj --source /tmp/dn/clip.webm
    $ or timeline insert-clip --track <video> --media <that item> …
    $ or timeline set-frame-rate --rate 30/1
    $ or export start --destination /tmp/dn/clip.webm --profile webm
    Encoding 60 frames at 1920x1080 into /tmp/dn/clip.webm. …
    after: md5=82deb82f…  (before: 1fc35cf1…)

**The project's own footage was replaced by a render of itself.** The media item still names the
path, so the next decode reads a WebM whose frames are the composition — a silent, permanent
substitution that no later command reports.

The reason a person could do this: the destination rule checks only that the path is ABSOLUTE and
that its extension matches the profile — both true here, because the source is a `.webm` and the
profile writes `.webm`.

**What it is not:** exporting onto the PROJECT file is already refused (`choose an absolute WebM
destination with a .webm extension`), because a project has no `.webm` suffix. The hole is only for
media whose extension matches a profile, which is exactly the case where the render looks plausible.

## Fixed

One check before anything expensive, beside the destination rule it belongs to:

    if let Some(matched) = source_named_by(session.project().media_items(), &destination) {
        return ExportResponse::failure(
            "EXPORT_DESTINATION_IS_A_SOURCE",
            format!("the export would replace {matched}, which this project is reading; choose another destination"),
        );
    }

**Compared by PATH, not by string.** `…/sub/../clip.webm` and `…/clip.webm` are one file, and a
host with symlinks has more spellings of one directory; `canonicalize` resolves both where the file
exists, which is the only case that can be replaced. A destination that does not exist yet cannot be
a source the project is reading, so the fallback to the literal path is right for it.

Verified by re-running the exact case above:

    the export would replace /tmp/dn2/clip.webm, which this project is reading; choose another destination
    SOURCE PRESERVED? YES

And a normal export to a fresh path still writes 1 571 992 bytes.

## Three lanes

- `an_export_onto_the_source_it_reads_is_refused_by_name` — the code AND the source's bytes unchanged.
- `the_same_file_under_another_spelling_is_still_the_same_file` — asserts the two spellings differ as
  paths and resolve to one file, then requires the refusal.
- `an_export_to_a_path_nothing_reads_is_still_allowed` — the guard must not become "no export may
  write where a file exists".

**Proven red** by `if false && let Some(matched)`:

    left: "SEQUENCE_FRAME_RATE_REQUIRED"   right: "EXPORT_DESTINATION_IS_A_SOURCE"

**That first red is also the lane's own lesson.** The alias lane originally asserted only
`!response.succeeded`, and the sabotage made it fail only because a DIFFERENT gate refused first — a
lane that accepts any refusal passes under a sabotage of the guard it exists to prove. It now
asserts the code.

## The gate that caught the missing sentence

`crates/or_app_bridge/tests/export_refusal_sentences.rs` failed the suite with

    a person would read the engine's own words for ["EXPORT_DESTINATION_IS_A_SOURCE"]

before I added the sentence to `exportRefusalSentence`. Fourth surface of the same rule and it worked
without being asked.

## What this does NOT claim

- That the check covers every source kind. It compares `MediaSourceRef::to_file_path`, so an Android
  SAF document URI is skipped — a host where such a URI can also be a local write target was not
  examined.
- That the refusal is the only way to lose a source. Anything that writes over a media file outside
  OR is outside this guard, and so is a destination reached through a hard link that `canonicalize`
  does not collapse (`canonicalize` resolves symlinks, not inodes).
- That a PNG-sequence export into a FOLDER holding sources is covered. The folder is refused only
  when the folder path ITSELF equals a source path, which cannot happen for a file; frames written
  inside a folder that also holds originals are not inspected.
