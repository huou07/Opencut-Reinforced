# Editing a group's room where the group is chosen

Date: 2026-11-19. Host: macOS (Apple M5). Revision: the bus-room-editor slice.

## The gap this closes

The named-buses slice (`269a006d`, `d1afd96c`) let the GUI MAKE a group with a default
room, and its evidence page said plainly that the GUI could not EDIT the room's decay,
mix, size or damping afterwards — the CLI could. So the documented dead end was: a person
makes a voice room in the mixer, hears it, wants it tighter, and has to leave the
application. That is exactly the "capability only a terminal can reach" shape this
mission exists to remove.

## The bridge

`update_timeline_bus_room(project_id, project_instance_id, expected_revision, bus_id,
room_decay_milliseconds, room_mix_hundredths) -> ProjectBusResult`, a read-modify-WRITE of
the whole bus set through `CommandEnvelope::set_timeline_buses` — the same command the
picker's `add` uses, so the two cannot disagree about what a valid bus set is.

The refusals live in a free function so they are assertable without a host, the same
pattern `usable_bus_name` already uses:

- `BUS_NOT_FOUND` — the group is not in this project. Answering success would make the
  person wait for a change that cannot come.
- `INVALID_BUS_ID` — the id is not an id.
- `INVALID_ROOM` — the resulting bus fails its own validity rule.

**`room_updated` replaces ONLY the room.** A bus can also carry a gate, an EQ, a
compressor, an echo and a chorus, and a setter that rebuilt the stages from a room would
erase every one of them the first time somebody moved a decay slider. The lane
`changing_the_room_keeps_every_other_stage_and_the_fader` asserts the EQ, the gain and the
pan all survive.

It also **keeps the size and damping the bus already had**, which the CLI can set and
this surface cannot. Editing decay must not quietly reset them; a lane asserts both
numbers come back unchanged.

## The view carries NUMBERS

`ProjectAudioBusView` gained `room_decay_milliseconds` and `room_mix_hundredths`. The
sentence alone was not enough: the sliders have to open where the group actually is, and
a panel that opened at the default would silently replace a room chosen on the command
line the first time somebody pressed Set without touching a slider. The first version
seeded the room only when a chip was PRESSED, so a track already feeding a group opened at
2500 hundredths instead of the group's 3000 — the lane caught it (`Expected: <3000>
Actual: <2500>`), and the fix seeds on open as well.

`ProjectAudioBus.hasRoom` (`roomDecayMilliseconds > 0`) decides whether the editor is
offered at all: a group with no room offers no sliders, and a track in no group offers
none either. Two lanes assert the absence, because a slider that would CREATE a room
behind the person's back is the same class of defect as a control that does nothing.

## The GUI

In the track mixer's GROUP section, after the chips, when the selected group has a room:

- `timeline-track-mix-room-title` — "Room on <group>", and the sentence that explains
  what a bus actually does: *every track in this group shares ONE room; its tail decays
  once, not once per clip.*
- `timeline-track-mix-room-decay` — a slider, 0.1–5.0 s in 49 divisions, labelled with the
  number it is setting.
- `timeline-track-mix-room-mix` — a slider, 0–100 % in 100 divisions.
- `timeline-track-mix-room-apply` — "Set the room", which writes without closing the
  dialog so the person can hear the change and adjust again.

Size and damping remain CLI-only, and the evidence says so rather than implying three
more sliders exist.

## Proof

- `crates/or_app_bridge/src/api/timeline.rs`, `mod bus_room_tests` (4): the other stages
  and the fader survive, size and damping are kept, an unknown group is refused, a
  malformed id is refused by name.
- `apps/or_app/test/track_bus_picker_test.dart` (+3): the sliders open where the group is,
  a group with no room offers no editor, a track in no group offers no editor.

**Proven red**: removing the seed-on-open (`Expected: <3000> Actual: <2500>`) and offering
the editor unconditionally (the no-room lane fails).

## What this is not

- Size and damping are still CLI-only, so a very large room can be made there and not
  tuned here.
- No before/after A/B: the change is audible by pressing Set with the transport running,
  and there is no bypass on the bus to compare against.
- No undo affordance beyond the project's own undo: pressing Set twice leaves two
  entries, which is right, but the dialog does not say so.
- The bus's gate, EQ, compressor, echo and chorus remain CLI-only; only the room is
  exposed, because a room is what a group is usually made for.
