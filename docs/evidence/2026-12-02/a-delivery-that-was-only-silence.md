# A delivery that was only silence

**Date:** 2026-12-02
**Defect:** a WAV export of a timeline with no sound wrote 192 000 bytes of zeroes and reported
`STARTED`.

## Measured

A 1080p clip whose file carries only a video stream (`ffprobe` answers `video`, no audio):

    $ or export start --profile wav --destination out.wav
    STARTED
    $ python3 -c "import wave; w=wave.open('out.wav'); d=w.readframes(w.getnframes()); print(len(d), sum(1 for b in d if b))"
    192000 0

Every byte zero. `volumedetect` reads `mean_volume: -91.0 dB`. The file is a valid WAV of one second of
silence, and nothing in the answer says the project had no sound in it.

## Why it is a defect and not a preference

The `wav` profile writes **no picture** — it is the one profile in this build where the file's entire
content is the mix. So a soundless project exporting WAV produces a file whose content is nothing, and
a person who receives it has a file that looks like a result. There is no later step that would reveal
it: unlike a video export, there is no frame to look at.

A video export of the same project is a different matter: it has a picture in it, and its silence is
the project's own answer. That is why the rule is stated as a question about the PROFILE, not about the
project.

## Fixed

    if !profile.writes_video() && program.audio_clips.is_empty() {
        return ExportResponse::failure(
            "EXPORT_NO_AUDIO",
            format!("nothing on the timeline makes a sound, so the {format_name} would be silence; \
                     add an audio clip first"),
        );
    }

Measured after: the same project answers
`EXPORT_NO_AUDIO: nothing on the timeline makes a sound, so the WAV would be silence; add an audio clip first`,
and the same project as WebM still `STARTED` and wrote 787 387 bytes.

**Proven red end to end** by disabling the branch: back to `STARTED (silence written)`, with
`bytes: 192000 non-zero: 0` on disk.

## The lane, and what it deliberately does not test

`only_a_profile_with_no_picture_refuses_a_soundless_timeline` asks `profile.writes_video()` for all five
profiles and pins the pairings, because the refusal is only correct if exactly one profile writes no
picture. A sixth profile with no picture would have to answer the question, and the assertion says so
rather than letting it inherit `PngSequence`'s answer.

It does not build a project. The branch needs a session, a program and a profile at once; the property
being protected is "which profiles are all-silence when the timeline is", and that is a property of the
profile table.

## What this does NOT claim

- That a project with an audio TRACK but no clips is covered. `audio_clips` is what the mixer reads; a
  track with nothing on it contributes nothing and is refused by this branch, which is the intent, but I
  did not test that shape specifically.
- That the refusal is right for a project with audio clips that are all MUTED or at -96 dB. Those still
  write near-silence and are not refused: the rule is "nothing makes a sound", and a muted clip is a
  sound a person turned off on purpose.
- That `EXPORT_NO_AUDIO` is reachable through the window. The delivery-size control may not offer WAV
  for a soundless project at all; I tested the verb.
