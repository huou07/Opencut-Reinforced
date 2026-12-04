# One place decides which timeline, and it decides it as a value

Occurred: 2026-11-30

## What the code actually was

The engine already had **one** place that resolved a scope: `timeline.sequences.command`
swapped a held sequence's timeline into the root slot, ran the same dispatch table, and
swapped it back. The root verbs took their arguments directly. So "where" was carried by
*which Rust function you called*, not by a value — and the two spellings did not have the
same rules.

The difference that mattered: **every root verb took the caller's `expected_revision`, and
the scoped verb read the revision from the session at call time.**

```rust
// before
expected_project_revision: described.summary.project_revision,   // read here, not given
```

That is not a degraded check. It cannot refuse. Two windows on one project edit the same
sequence, both succeed, and the loser overwrites the winner — the exact case
`expected_revision` exists for, and the case the root verbs have prevented since the first
one was written. The Dart gateway made it invisible by accepting a `ProjectReadModel current`
and never reading it.

## The design

`TimelineScope` (`crates/or_core/src/timeline.rs`): `Root`, or `Sequence(SequenceId)`.
**Not** on `CommandEnvelope` — a scope is a property of a timeline command, and putting it on
every command would claim a `media.add` could happen inside a shot.

`ProjectSession::dispatch_timeline_command(scope, command_id, schema_version, arguments)` is
the single entry point:

```rust
match scope {
    TimelineScope::Root => self.dispatch_command(command_id, schema_version, arguments),
    TimelineScope::Sequence(sequence_id) => self.apply_sequence_timeline_command(
        sequence_id, command_id, schema_version, arguments,
    ),
}
```

and the JSON verb now PARSES and then hands over to it, so a surface that reaches the scope
by a different spelling cannot reach different rules. The swap body was split out
(`apply_sequence_timeline_command`) so the typed path does not serialise a command back into
JSON only to parse it again.

Three properties of the swap were already right and are now written down where the function
is: the root is put back whether or not the inner command succeeded; the inner undo entry and
redo stack are discarded so one Cmd+Z undoes "the edit inside the shot"; and the registry is
validated BEFORE it is installed, so a refused edit has not happened.

## The window half, and what was rejected

The obvious reading of "every mutation callback carries a scope" is to add a parameter to the
panel's callbacks. Measured, that is: 52 callback signatures, 52 call sites inside the panel,
87 assignment lines at `editor_shell_preview_screen.dart`, ~50 shell handlers, and five fake
gateways — about 250 edits. More importantly it does **not** prevent the accident it is meant
to prevent: `TimelineEditTarget` is valid at every call site, so a control wired to the wrong
scope still compiles.

What shipped instead is ONE value per panel:

```dart
TimelineEditTarget get _timelineEditTarget => editTargetFor(_openSequence);
```

a getter, not a field, because a stored target can fall out of step with the fact that
decides it — close the drill-in, forget to reset, and the next edit is aimed at a sequence the
panel is no longer drawing. The data the panel draws comes from the same place
(`_timelineData`), so the target and the data cannot disagree, and the routing happens once
per control:

```dart
onDeleteClip: _openSequence == null
    ? widget.onDeleteTimelineClip
    : (expected, clip) => _removeClipInsideOpenSequence(clip),
```

## Four things found on the way

1. **The stale-revision defect** above — the reason for the whole slice.
2. **`TimelineEditTargetSequence` had identity equality.** A lane caught it: two spellings of
   one scope compared unequal, so a guard written as "is this still the timeline I started
   editing" would have answered *no* every time. Both variants now carry value equality.
3. **A dead field.** `EditorTimelinePanel.onAddMarker` was declared, passed from both call
   sites, and never called — markers are added through `onRequestMarker`, which the create
   menu actually uses. A field nobody calls reads as a wired capability, so it was removed.
4. **`timeline.clip.update` does not take a track or a start.** It takes the duration and the
   content; reusing the `insert_content` argument object answers `InvalidArguments` with no
   hint. The round-trip lane had to spell it out.

## What is proven

| Claim | Lane | Proven red by |
|---|---|---|
| A stale window cannot write | `a_scoped_edit_from_a_stale_window_is_refused_rather_than_applied` | restoring the defect: `a stale window must not be allowed to write` |
| Root and sequence share one body | the five core `sequences.rs` lanes | routing `Sequence` into the root table fails 10 lanes |
| An edit inside a shot changes what the root draws after returning | `an_edit_inside_a_sequence_changes_what_the_root_draws_after_returning` | the same sabotage |
| Two spellings of one scope are one scope | `two different open sequences give two different targets` and its neighbours | the identity-equality version failed this lane |
| A sequence is reshaped for the panel, not re-modelled | nine lanes in `timeline_sequence_view_test.dart` | — |

## Three more lanes, and the one that made the boundary real

| Claim | Lane | Proven red by |
|---|---|---|
| A clip can be cut inside a shot and the root does not move | `a_clip_split_inside_a_sequence_is_two_clips_there` | pointing the scoped split at the root verb |
| A clip belongs to ONE shot, not to a clip id | `a_clip_from_another_sequence_cannot_be_edited_through_this_ones_scope` | making the sequence lookup accept the first sequence it sees |
| A title written from the timeline goes into the shot | the widget lanes plus the scoped insert they reach | — |

The second one is the one worth keeping. A scope and a clip id are two independent arguments,
so a caller can pair one shot's scope with another shot's clip, and the correct answer is
`TIMELINE_CLIP_NOT_FOUND` — because the engine resolves the clip inside the timeline the scope
selects. Without that, "scope" would be a label rather than a boundary, and a caller who
mislabelled one argument would edit a shot they were not looking at.

`split_sequence_clip` and `ripple_delete_sequence_clip` were added for the same reason: the
panel now offers cut and ripple-delete, and a control with no scoped door reaches the root
verb, which on a sequence's clip id would cut a root clip that happens to share it. The second
half of a split is a new clip, so its id is minted at the bridge exactly as the root verb mints
it: the engine is told which clip to make, not asked to invent one.

**Add title** inside a drill-in writes into the open sequence at the playhead, creating a text
track when the sequence has none. The refusal committed an hour earlier (hiding the control)
was the right answer while there was nowhere for the clip to go; now there is, so the control
reaches the scoped insert instead of refusing.

## What this does NOT claim

* **No full GUI round trip is proven by a lane.** The window's open→edit→close path is
  covered in pieces — the panel's controls, the derived target, the reshaped data, and the
  engine's round trip — but not by one widget lane that drives `AppShell`, because the shell
  needs a live bridge and a lane built on a fake gateway would be testing the fake. The
  manual walk through the CLI verbs is recorded in the previous evidence page.
* **The panel's 52 callbacks still take no scope parameter.** That is the design, argued
  above; it is not an oversight, and this page is where the argument lives so a later reader
  does not "fix" it back.
* **Plugin system is out of scope** by the owner's decision (ADR 0023), unchanged.
