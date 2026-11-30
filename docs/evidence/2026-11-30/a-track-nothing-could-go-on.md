# A caption track you could create and never use

Occurred: 2026-11-30

## The shape of it

The sequence panel lists the track kinds a person can add inside a shot: video, audio, text —
and, in the row that tags a track, "Caption". `timeline.track.add` accepts a caption track, and
`timeline.clip.insert_content` accepts the pair `(Caption, Caption)`; both are scoped verbs, so
the engine could always do it.

What was missing was a DOOR. The bridge had `insert_sequence_text_clip` and nothing for a
caption, so:

* a caption track could be created inside a shot and then held nothing, because the only insert
  the window offered wrote a TEXT clip — which the engine refuses on a caption track;
* the panel's own label table had a `caption` arm, so the surface knew the kind existed.

A track kind a person can create and cannot use is worse than an absent one: it reads as a
feature that is broken rather than one that is not there.

## The fix

`ProjectHostHandle::insert_sequence_caption_clip` — the same shape as the title door, routed
through the one scoped entry point so it cannot grow its own copy of the allowed-verb list, the
schema version or the revision rule. The gateway gained the matching method, and the panel now
draws **Add a caption** beside **Add a title**, each gated on its OWN track kind:

* a sequence with only a caption track shows the caption button and no title button (the engine
  would refuse a title there);
* a sequence with only a text track shows the title button and no caption button;
* both buttons name the track they will write to and append after everything already in the shot,
  so neither can be pressed into an overlap refusal.

## The lanes

| claim | lane |
|---|---|
| a caption inserted inside a shot lands on its caption track and the root gains nothing | `a_caption_inserted_inside_a_sequence_lands_on_its_caption_track` (bridge) |
| a caption track offers a caption and not a title | `a caption track offers a caption and not only a title` (Flutter) |
| a text track offers no caption button | `a sequence with no caption track offers no caption button` (Flutter) |

**Proven red** by making the caption offer select the TEXT track instead of the caption track:
`Found 0 widgets with key [<'sequence-insert-caption'>]`. The first sabotage attempt — disabling
the null check on the offer — failed at LOAD time with a compile error rather than at the
assertion, which is worth recording: a sabotage that does not compile proves only that the
compiler was watching.

## What this does NOT claim

* **Captions inside a sequence are not surfaced on a waveform or a subtitle lane of their own.**
  They are text layers like titles, drawn at the time they occupy; the panel lists them and the
  renderer draws them.
* **The sequence panel still does not offer an audio track insert of its own.** It can create the
  track, and audio comes from media clips, which arrive through the drill-in's own media path.
