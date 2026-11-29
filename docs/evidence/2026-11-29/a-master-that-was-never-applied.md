# A master that was never applied

Date: 2026-11-29

## How it started

I set out to make a nested programme carry the sequence's own master and buses, on the
plausible argument that a sequence with its own master mixes through it when it is drawn on its
own, so it should mix through the same one when a compound clip draws it.

## Why that was wrong, and how I found out

`apply_master_bus` runs **once**, at the end of the root programme's mix. Nothing reads a nested
programme's master. The field would have carried a value nobody consulted — and if anything ever
did consult it, the outer master would be applied twice: once by the nested programme, once by
the root. A quieter and worse bug than the one I was chasing.

The build passed, the workspace was green, and the change was still dead code. That is the whole
argument for reading the consumer before adding the field.

Reverted, and the five terse lines were replaced with what they mean:

```rust
// A nested programme states NO output stage of its own, and that is a
// decision rather than an oversight: its sound is flattened into the outer mix
// (`push_sequence_audio`), where the outer master applies ONCE.
master: or_core::MasterBus::default(),
buses: Vec::new(),
```

## The defect that survived

Reverting exposed the real question: **can a held sequence hold a master at all?**

It could. `HeldSequence` owns a whole `ProjectTimeline`, so a file can carry a master and named
buses on a sequence — and the flattening ignores both. A person opening that file sees `-600`
dB and has no way to learn that it is not applied.

Two doors, both now closed:

1. **Nothing in the product can set one.** `timeline.master.set` and `timeline.buses.set` are
   deliberately absent from `SEQUENCE_EDIT_COMMANDS`, so a sequence cannot be told to run them.
   Lane `a_sequence_cannot_be_told_to_set_an_output_stage` — a track add inside the sequence
   still lands first, so the refusal is provably about the master and not about the scoped verb
   being broken; the refusal is `TimelineSequenceCommandNotAllowed`, which says "not a sequence
   edit" rather than "wrong arguments". **Proven red** by adding the verb to the allow-list.
2. **A file that carries one is refused on read.** `validate_sequence_registry` rejects a held
   timeline whose master is not unity or which has any bus. Lane
   `a_sequence_that_states_an_output_stage_cannot_be_written`; **proven red** by deleting the
   check.

The check lives in the registry validator rather than in `validate_compound_references`, and the
first attempt was the latter — which broke two existing lanes
(`a_bus_survives_being_written_and_read`, `a_track_pointing_at_a_bus_keeps_it_and_a_dangling_one_is_refused`)
because that walk is also called for the ROOT, and the root must be allowed both. A `depth > 0`
guard would have worked, but the registry loop is the place that already knows a timeline is
*held*, which is the actual condition.

## A lane I wrote and then deleted

The first version asserted `inner.master.is_unity()` on a `PreviewProgram` built by the test
module's own `programme()` helper — which sets that field itself. It could not fail, and it
passed under a sabotage of `resolve_sequence_program` because it never called it. Deleted rather
than kept: a green lane that cannot go red is worse than no lane, because it reads as coverage.

The honest statement of what the flattening does carry — gain, pan and routing on the clip and
its track — is in `push_sequence_audio`'s doc, and the sequence's master is named there as
belonging to the outer stage.

## What this does NOT claim

- **Not that a sequence can be mixed independently.** It cannot; that is the flattening decision
  (one mixer rather than two), and this makes the limit explicit instead of silent.
- **Not that a bus inside a sequence is useless.** It works — it resolves in the *outer*
  programme, which is where the sound goes. Only the sequence's OWN bus list is refused.
