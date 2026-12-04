# Named audio buses

Date: 2026-11-18. Host: macOS (Apple M5). Revision: the buses slice.

## The problem this closes

Every audio effect in OR is attached to a CLIP. That is right for a grade and wrong
for a room. Two people talking into one microphone-over-IP session cannot share one
reverb: each clip runs its own `ReverbSettings`, so the mixer runs the room twice over
what one room heard once. The two tails then SUM at the mix point. The result is not
"two voices in a room" — it is two different rooms with two tails, louder and thicker
than anybody asked for, and there was no control that could say "these two are in the
same space".

The capability matrix carried this as `Buses and routing | MISSING`, with the note that
the master is not a bus because a bus can be several. That row is now PARTIAL.

## What a bus is, and what it deliberately is not

An `AudioBus` holds a name, its own `AudioBusStages`, a fader and a pan. A `TrackState`
holds `bus: Option<BusId>`.

A bus is NOT a track and NOT the master. The master is what every channel reaches; a
track is what one strip of the timeline reaches. A bus sits between them, and a project
may hold up to 16.

A bus is also NOT a clip-shaped effects container. `AudioBusStages` carries a SUBSET of
`AudioSettings`: noise reduction, voice enhancement, EQ, compressor, echo, chorus and
reverb — and no `fade_in`, no `fade_out`, no `gain_automation`, no `pan_automation`.
A bus has no position on the timeline, so a fade has no start to fade from and an
automation curve has no time axis to read. `to_settings()` fills those from
`AudioSettings::DEFAULT` and a lane asserts they stay at their defaults, so a later
round cannot quietly make a bus carry a control that does nothing.

The bus is chosen on the TRACK rather than on each clip because a track is the mixer
strip: moving a clip along its track must not move it in or out of a group, and a clip
inserted later joins the group its track already feeds.

## The mixer: why a bus cannot run inside a clip's chain

`ClipDsp::process` runs a clip's whole chain on one block. A bus cannot ride in there:
its room has to hear the SUM of everything feeding it, and clips arrive one at a time.
So `BusMixer` keeps one buffer and one `ClipDsp` per bus. At the top of each block every
buffer is cleared to the block's size; each clip's samples are mixed into its bus's
buffer instead of the output (`destination`); after every clip, `finish_block` runs each
bus that received something and folds it into the mix.

The DSP state lives in the mixer, not in the bus value, so a room does not restart at
every block boundary — the same reason the clip gates live in a map across blocks.

Both paths use it: `mix_audio_window_cached_bussed` (the preview's pre-decoded path) and
`mix_audio_window_bussed` (the streaming path), plus `write_export_audio_until_bussed`
so the export mixes what the preview measured. The old signatures survive as
`#[cfg(test)]` wrappers that pass an empty bus set, which is what "no grouping" means.

## The measurement, and why it is the tail's scaling

The lane is `two_tracks_on_one_bus_hear_one_room_instead_of_two`. Its first draft
measured "two per-clip rooms are louder than one shared room" and FAILED with
`both mixes must carry a tail, or nothing is being measured: 0 and 0.0002` — because
the cached path expects the per-clip chain to have run ALREADY, so the per-clip arm's
clips had a `ReverbSettings` that never ran. The lane was wrong, not the mixer, and the
failure said which.

The rewording uses a property instead of a comparison between two guesses. Reverb is
(approximately) linear, so one feed of amplitude `a` leaves tail energy `e ~ a²`, two
IDENTICAL feeds summed into one bus leave `4e`, and two separate rooms leave `2e`. So
the discriminating question is "did the room hear one feed or two", and the lane
measures `run(["a","b"]) / run(["a"])` and requires it above 3.0. A room that ran per
clip cannot reach it.

Proven red by routing every clip straight to the output and skipping `finish_block`:
`one feed must leave a tail, or nothing is being measured`.

## Two refusals, kept apart

`timeline.buses.set` writes the whole set at once, because a bus and the tracks feeding
it are one mixer decision — an undo that restored a removed bus but not the track
assignments would leave a file naming a channel that is not there.

It refuses in two different ways, and the first draft got this wrong: it answered
`TIMELINE_BUS_NOT_FOUND` ("audio bus was not found") when the real problem was that a
REMOVED bus was still being fed. A person reading that goes looking for a bus that is
right there in the list. The two are now separate:

- `TIMELINE_BUS_IN_USE` — the new set would drop a bus a track still feeds.
- `TIMELINE_BUS_NOT_FOUND` — a track names a bus that was never in the project.

## Validation, and one correction it forced

`ProjectTimeline::validate` checks that a track's bus exists in the same timeline and
that the track's kind can feed one. The first version allowed only `TrackKind::Audio`
and refused a video track — which is wrong: a video clip's own soundtrack reaches the
mixer, so a group gathering two cameras' sound has to be able to hold them. The rule is
`TrackKind::can_feed_audio_bus()` (`Video | Audio`); a text or caption track has no
audio stream at all.

A dangling reference is REFUSED rather than silently dropped, and that is deliberate:
dropping it would open the file with the tracks quietly back on the master and the
person would hear the difference with nothing on screen to explain it. Proven red by
removing the existence test from validation:
`a track naming a bus that is not in the file must be refused, not quietly returned to
the master`. The FIRST draft of that lane did not prove it either — it broke the
reference with `str.replace(bus_id, new_id)`, which renamed BOTH the bus and the track
pointing at it, leaving a file that still agreed with itself. It now moves the track's
reference on its own, which is the state a hand-edited file really holds.

## The file format

`ProjectTimelineV7.buses: Vec<AudioBus>`, `#[serde(default, skip_serializing_if =
"Vec::is_empty")]`. No version bump: every older file simply has no key, and
`deny_unknown_fields` never sees one it did not write, so a build that predates buses
opens and rewrites such a project unchanged. A lane asserts the key is ABSENT from a
project with no buses, because an empty list written anyway would make every old
project gain a key its build refuses.

`a_bus_survives_being_written_and_read` compares the STAGES, not the count: a
compatible addition rots where a version bump cannot — the writer forgets a field, every
in-memory lane still passes, and the first save drops the grouping.

## Surfaces

- CLI: `or timeline buses`, `or timeline add-bus ...` (name, fader, pan, and the stages
  a bus can carry), `or timeline remove-bus --bus BUS_ID`, and
  `or timeline set-track-state ... --bus BUS_ID|none`. The set-track-state default is
  the bus the track ALREADY feeds, so adding a grade does not silently un-group it.
- A real run on a scratch project: add-bus wrote
  `stages.reverb.decay_milliseconds = 900`; two audio tracks both read back with
  `state.bus = <id>`; `remove-bus` answered `TIMELINE_BUS_IN_USE`; after `--bus none`
  on both, the same call succeeded and `bus_count` returned 0.
- Bridge: `ProjectAudioBusView { id, name, summary }`, carried on
  `ProjectTimelineTracksView.buses` (a second query inside the same bridge call,
  because a `QueryResult` carries one payload and reading buses out of the tracks
  response would hand back an empty list every time). `ProjectTimelineTrackStateView`
  gained `bus` AND `update_bus`.
- `AudioBus::summary()` lives in the domain, not in a UI: a picker, a CLI listing and
  this page should not each invent words for the same stages. It reads
  `room 0.9s at 30% · double x2 at 0.80Hz · EQ · fader -6.0 dB`.
- GUI: the track mixer dialog gained a group picker under the pan control. It explains
  why grouping is the way to share a room, shows the chosen bus's `label`
  (name + summary), and offers Master plus one chip per bus. `updateBus` is a separate
  flag for the same reason `updateEffects` is: without it "back to the master" and
  "leave the grouping alone" are both `null`, so choosing Master would change a chip's
  colour and nothing else. Three widget lanes in
  `apps/or_app/test/track_bus_picker_test.dart` assert the VALUE handed back, not the
  chip's appearance; the Master lane is proven red by dropping the flag.

## A real layout defect this found

Adding the picker overflowed the dialog: `A RenderFlex overflowed by 60 pixels on the
bottom`. The content is now a `SingleChildScrollView` rather than a shorter control —
shrinking the picker would put the one thing that lets two voices share a room out of
sight. The widget lanes then hit the follow-on trap: an 800×600 test window leaves the
chips below the fold, and a tap on a widget that exists but is off-screen lands on
whatever is in front of it. `ensureVisible` first, as the inspector lanes already do.

## The GUI can now make a group, and one defect that came with it

The picker gained a "New group" chip that calls `add_timeline_bus` and SELECTS what it
made. Two things had to be true for that to be honest, and both were learned by the
lane:

1. The empty state must still show the picker when a group can be MADE. The first
   version hid it whenever `buses` was empty, so a project with no groups had no way to
   get one from the mixer — an empty state that is a message rather than a control.
2. The dialog keeps a LOCAL copy of the bus list. `buses` is what the project held when
   the dialog opened, so a group created inside it is not in that list, and looking the
   new id up there made the chip read "Group: a group this project no longer lists"
   about the group the person had just made. The lane failed with exactly that before
   the copy existed.

The name rules are a pure function, `usable_bus_name(name, existing)`, so the refusals
can be asserted without a host. The first attempt at that lane compared string literals
to themselves and could not fail; it now pins trimming, the inclusive name bound, and
the inclusive group count — proven red by changing `>=` to `>` (`left: Ok("One too
many")`).

`add_timeline_bus` takes a name and a room (decay, mix) and always writes a room,
because a group with no stage is a grouping nothing can hear. A group with no stage at
all is still expressible by hand and by the CLI.

## What this is not

- No bus send AMOUNT: a track feeds exactly one bus, not a fraction of one. A send
  matrix (many buses, one track feeding several at different levels) is not built.
- No bus-to-bus routing, no sidechain, no per-bus metering in the panel.
- No GUI for EDITING a bus: the mixer has a "New group" control that creates one with a
  default room (900 ms at 25 %) and selects it, but the room's decay, mix, size and
  damping can only be set from the CLI or by editing the file. `add_timeline_bus` is
  the bridge method that carries a name and a room size; shape is the remaining gap.
- No solo/mute on a bus.
- No evidence that two full projects opened at once mix independently through buses.
