# Specification — Editing

Status: READY
Last reviewed: 2026-12-06

Scope: the timeline editing contract — data model, command set, exact time
semantics, interaction dispatch and undo. Playback is in
[preview-playback](../preview-playback/spec.md); how the command path enforces
ownership is in [architecture/spec.md](../../architecture/spec.md).

Owning documents: [features/editing.md](../../../features/editing.md),
[architecture/control-plane.md](../../../architecture/control-plane.md).
Implementation: `crates/or_core/src/application/`, `crates/or_cli/src/`,
`apps/or_app/lib/`.

## Purpose

An editor must be able to change a timeline from the UI, the CLI and an agent and
get the same result, with an undo that always matches what happened. That requires
one validated command path with exact, comparable values.

## User-visible behaviour

- A user selects clips, drags them, trims edges, splits at the playhead, ripples
  a deletion, and undoes the whole gesture with one undo.
- A dragging preview is presentation only; the timeline changes once, when the
  gesture dispatches its command, so a cancelled drag leaves no trace.
- Right-clicking a clip acts on that clip. A destructive action names its
  consequence.
- A command from the CLI or an agent produces the same state as the equivalent
  gesture in the app.

## Requirements

- **R1** Track kinds are closed: Video, Audio, Text and Caption. Clip content is
  closed: Media, Text and Caption. Adding a new kind is a schema and contract
  change, not a local extension.
- **R2** Clip identity is a stable ID that survives move, trim, split, undo and
  save/reopen. A split MUST create the right-hand clip with a Rust-generated ID.
- **R3** Time is exact and rational, expressible in seconds or frames, and
  half-open at the content end. A duration of zero is not a clip.
- **R4** Trimming changes the clip's source range losslessly; it MUST NOT
  re-encode, resample or rewrite the referenced media.
- **R5** Text and Caption clips carry no media ID and no source range. Any
  operation that behaves as if they had one is a defect.
- **R6** A move within a track and a move across tracks MUST be distinguishable
  commands, and a multi-clip group move MUST be one command with one history
  entry.
- **R7** Ripple delete MUST shift only later clips on the same track. It MUST NOT
  move other tracks.
- **R8** Every mutation MUST be reachable from the CLI with the same validation
  and the same resulting state as the UI (`timeline …`, `media …`).
- **R9** Every gesture MUST dispatch exactly one command. Flutter MUST NOT apply
  optimistic geometry and reconcile later.
- **R10** Snapping MUST come from the canonical marker-aware query with revision
  and project-instance guards, and visible feedback MUST appear before the
  command is dispatched.
- **R11** Keyboard shortcuts MUST resolve through one shell `Shortcuts`/`Actions`
  map and MUST NOT fire while a text field has focus.
- **R12** Timeline reads MUST be paged, with 100 clips per page and an explicit
  "load more"; a page MUST NOT require loading subsequent pages. A clip's media
  name MUST therefore arrive with the clip: a presentation layer that resolves
  the name from the media library can only name what its loaded page holds, and
  the fallback for everything else was an internal media id.
- **R13** Undo MUST restore state, not replay inverse commands; a failed command
  MUST leave no history entry.
- **R14** Freeze is one boolean on media content and MUST preserve the real
  `source_range`, so unfreezing restores the footage and trim/split keep behaving
  normally.
- **R15** Playback speed is per-clip and exact (1/16×–16×); reverse is a separate
  flag. Neither is a presentation-only setting.
- **R16a** A sequence MUST be created and removed by a command, not by writing a
  file: `timeline.sequences.create` takes the three things decided before drawing in
  one (its name, its frame rate, its canvas) and `timeline.sequences.remove` refuses
  while any compound clip still names it. A removal that left a dangling reference
  would not be an edit — it would be a project the encoder refuses, so the refusal
  belongs where it can name the clip rather than at save time. Two verbs rather than
  one whole-set write, because a sequence carries a timeline and a timeline is edited
  clip by clip through the commands the root timeline already uses.
- **R16a1** A value a held sequence HOLDS MUST be a value the renderer APPLIES. Its sound is
  flattened into the timeline that draws it, so the OUTER programme's master applies once and a
  bus an inner track names resolves in the OUTER programme: a sequence's own master gain or bus
  list would therefore be silently ignored, so `timeline.master.set` and `timeline.buses.set`
  are not verbs a sequence may run and `validate_sequence_registry` refuses a filed timeline
  carrying either — the root is allowed both, because it is the programme that applies them.
  A nested sequence is drawn through `render_integrated` at ITS own shutter, so the per-frame
  cost is the PRODUCT of the two levels' sample counts, not their sum: the widest outer shutter
  over the widest inner one is 1 332 whole renders for a single frame. Both levels stay separately
  bounded; the product is why `MAX_BASIS_POINTS`' own comment says "grows with" rather than
  "linear in". Because neither control can show that product, the renderer REFUSES a frame whose
  cost exceeds `MAX_NESTED_SHUTTER_SAMPLES` (256) with the code `SHUTTER_NESTING_TOO_COSTLY` and a
  sentence naming the number, checked BEFORE the first sample so a refusal is not a stall with a
  message at the end. 256 admits every combination a person is likely to author (180° over 180° is
  36; the widest over 180° is 216) and refuses only the extremes. It is refused rather than
  silently reduced: halving somebody's motion blur and saying nothing is a wrong picture that
  looks finished.
  The same rule ADMITS the three values the nested programme is genuinely built from —
  `sequence_frame_rate`, `sequence_canvas` and `shutter` — so all three are verbs a sequence may
  run. Refused rather than ignored, because an ignored value is a file a person opens, reads a
  number from, and cannot learn is not in use.

- **R16c** A compound clip MUST be PLACEABLE from the app, and MUST survive a copy
  and a paste as the same kind of clip. A person placing one chooses a sequence by
  NAME from a list of the sequences the project holds — `project.sequences` reaches
  the app as a summary per sequence (id, name, track and clip counts, frame rate,
  canvas), never the inner timelines, because a picker that cost as much as opening
  every sequence would be a picker nobody opens. The clipboard for a compound clip
  carries the sequence it names and nothing else; a compound clip whose sequence is
  absent is not copied at all, because recreating it would mean inventing a
  reference.
- **R16b** A compound clip MUST be DRAWN: the picture it contributes is the
  sequence's own frame, byte for byte, rendered by the same renderer at the
  sequence's own canvas. A nested programme is resolved while the programme is built
  rather than while a frame is drawn, because a nested timeline cannot change inside
  one revision and resolving it per frame would run the same query walk sixty times a
  second. The recursion is bounded by `MAX_COMPOUND_DEPTH` at the renderer as well as
  at the document, because a document is validated when it is READ and another window
  may have saved since. A nested sequence's sound is NOT mixed, and a compound clip
  therefore reports that it carries none: a mixer row that moves for a reason the
  mixer does not share is worse than one that cannot move.
- **R16h** The EXPORT path MUST draw a compound clip exactly as the preview does. Both
  doorways onto a frame (`RenderResources::render_with_size` for the window and
  `render_integrated` for the export) reach one implementation, so a compound clip's
  picture is the nested programme rendered by the same renderer at the same size — and a
  lane MUST assert it through `render_integrated`, because a nested branch added to only
  one door would leave a layout lane and a hand-built draw lane green while the export
  wrote a black rectangle. The exported frame MUST be the sequence's own frame byte for
  byte, and an exported compound clip MUST NOT be blank.

- **R16i** A compound clip whose window is LONGER than the sequence it names MUST draw
  nothing past the sequence's end — the same answer every other clip gives past its own
  end — and MUST NOT hold a stale picture or a frozen last frame. Nothing clamps a nested
  time to the sequence's `content_end`: the nested programme is simply asked for a later
  instant, every inner clip has ended, and the frame is the background the render was
  asked for. Holding the last frame instead would be a decision, and a lane pins the
  current one so that changing it is a decision too.

- **R16j** A chain of compound references deeper than `MAX_COMPOUND_DEPTH` MUST be refused
  by the LAYOUT as well as by the document, and the layout's refusal MUST happen before the
  project is asked anything — a guard that queries first has already spent the read it
  exists to prevent. The two checks agree at the boundary by construction: the document
  starts at depth 1 per compound clip and refuses `depth > 3`, so it accepts three links;
  the layout starts at 0 and refuses `depth >= 3`, so three links reach `resolve(2)` and
  four are refused by both. The layout's check is defence in depth — the document could be
  edited by another window since it was read — and a lane MUST drive it directly, because a
  document read from disk can never present it and a guard nobody has seen fire is a
  comment with a branch around it.

- **R16k** A sequence a person made must be one they can PUT something into. The window
  MUST offer a way to add content to a held sequence, not only to add a track, read it and
  take a clip out: a sequence that can be created but never filled is a feature that stops
  one step short, and the compound clip drawing it stays transparent. The offer MUST be
  reachable from BOTH states — a sequence with no tracks and a sequence with tracks but no
  clips — because a sequence with a text track and nothing on it is not empty, and a button
  that appears only in the empty state is unreachable on the one path that matters ("add a
  text track, then a title"). It MUST be ABSENT rather than disabled when there is nowhere
  to put content, and a title appended to a sequence that already holds clips MUST start
  after the last of them, because starting at zero lands on top of what is there and is
  refused as an overlap.

  The words a title carries MUST be asked for rather than invented: a placeholder title is
  a clip nobody wrote, and the panel that would fix it is the timeline this surface has not
  swapped to. Backing out of the question MUST answer NOTHING, distinct from a blank
  answer, so a caller cannot mistake a cancel for a title of spaces.

- **R16l** A held sequence's programme MUST be laid out from the sequence's OWN tracks and
  clips, which arrive together in one answer, and not re-read by track id from the root
  timeline. The two are different readers for a reason — the root pages, a sequence does not
  — and a layout that goes through the paging reader fails `TimelineTrackNotFound` for every
  sequence track, because those ids exist nowhere in the root. A lane MUST walk the whole
  path a person takes (create the sequence, add a track inside it, insert content, place a
  compound clip on the root, load the programme, draw a frame) and assert both that the
  nested programme is not empty and that the drawn frame is the sequence's own bytes: a
  layout lane that builds its inner programme by hand cannot see this, and neither can a
  verb lane that never loads a programme.
  The same lane MUST also render the frame through the EXPORT door
  (`render_integrated` with the export's own arguments), because the preview and
  the export are one implementation today, and a nested branch written for the
  preview alone would keep the preview lane green while every export wrote a
  black rectangle.

- **R16m** A render snapshot MUST cover what a frame actually SHOWS, which is a clip's
  content as well as its settings, and MUST cover every held sequence a compound clip draws.
  A digest over settings alone answered "unchanged" for two edits that change every pixel —
  rewriting a title, and pointing a compound clip at another sequence — because both leave
  `ClipSettings` identical. Everything downstream of that digest believed it: render-plan
  reuse and the delivery record both decide "already made" from it, so a renamed title could
  return the previous export byte for byte. A lane comparing two documents built by two CALLS
  does not test this, because a snapshot folds the project id in and two calls mint two ids;
  the comparison MUST be one document read before and after an edit, and MUST assert that
  the clip's own digest moved rather than only the project-level digest.
  A held sequence's CANVAS MUST also be folded in: its clips are scaled into it, so resizing
  a sequence changes every pixel of the compound clip while every inner clip's digest stays
  identical. It rides on the sequence's first inner clip rather than in a field of its own,
  because a sequence with no clips draws nothing and a sidecar shape should not change for a
  fact that is not about a clip.

- **R16n** A sequence that states no canvas MUST be drawn at the size of the biggest video
  clip it holds, not at a blank preview's size. `MAX_BLANK_*` is what to show when there is
  NOTHING to show; using it for a sequence that has content sizes a real 1080p inner clip at
  640×360 and the compound layer is then upscaled into the frame, which is visible softness
  surviving every later stage. The canvas control lets a person clear one, so this is a state
  the product can reach. The caller's frame is still a ceiling, and a sequence of titles — with
  no video clip to measure — still falls back to the blank size.
  A compound clip MUST likewise state the size of the sequence it draws: it is a video clip
  as far as measuring is concerned, and a compound clip that stated nothing left a sequence
  holding only compounds unmeasurable — so nesting two levels deep fell back to the blank size
  and downscaled a 1080p picture for no reason.
  A DRAWN clip MUST NOT take a decode shortcut, whatever size it states:
  `direct_video_clip_at` and `clip_covers_output` hand a decoded source straight to the encoder,
  and a compound clip has no source to decode. That exclusion used to happen by ACCIDENT — a
  compound clip stated no dimensions, so the size test rejected it — and restoring the
  dimensions turned the accident into `EXPORT_MEDIA_DECODE_FAILED: the media source file does
  not exist`. A predicate that is right for the wrong reason fails the day the reason goes away.

- **R16o** Removing a sequence MUST be refused while ANY sequence draws it, not only while
  the root timeline does. A compound clip on a held sequence's own track names its target just
  as plainly, and a root-only scan let `timeline.sequences.remove` delete a sequence another
  sequence still drew: the command reported success and produced a project the encoder then
  refused, so the next SAVE failed with no edit in between to explain it. The sequence being
  removed is skipped, because its own clips go with it, and one predicate serves both scans so
  a rule written once cannot disagree with itself.

- **R16p** A surface that shows a compound clip MUST show the sequence's NAME, never its
  id. A sequence id is an internal identifier, and the contents panel — the one surface that
  exists to say what a clip contains — labelled it `Sequence 02426a3e-bc39-…`. This is the
  same rule `media_name` already carries for a media clip, and it failed here for the same
  reason: the name was available in another query and nobody threaded it through. A name the
  project no longer holds answers nothing, so a dangling reference reads as `Sequence` rather
  than as a UUID.

- **R16q** A project's `content_end` MUST be extended only by a clip that actually
  contributes a picture or a sound. It is what the export encodes and where the viewer's
  playhead stops, and it advanced before any judgement about the clip at all, so silencing a
  track and then moving a long clip past the end made the delivery longer — seconds of
  background after the last frame anybody could see, which no picture lane could notice because
  the extra frames were not wrong, only unasked for. The flag pair `render_track`/`render_audio`
  cannot answer it alone: both are per TRACK while the answer is per CLIP (an audio track draws
  nothing, a text track sounds for nothing, a video clip's soundtrack follows the mute), so the
  advance is taken from what the layout actually PUSHED.

- **R16r** The contents panel MUST let a person MOVE a clip and TRIM either of its edges
  inside the sequence. Before this it could add a track, put a title in and take a clip out —
  so a person could see a shot's contents and change almost nothing about them, which reads as
  a read-only panel with two buttons rather than as an editor. The move asks for a time in
  SECONDS and answers an exact rational composed from the typed thousandths, because a
  rational is the project's time rather than a person's: asking for `numerator` and
  `denominator` makes everyone who wants "one and a half seconds" do division at the door. Text
  that is not a time is refused with a sentence rather than truncated (`1.2345` is not
  `1.234`), a negative start is refused with its own sentence, and the trim is a fixed
  one-second step rather than a drag, because the panel is a list and a drag would be a second
  gesture language beside the timeline's.

  The inner arguments for both MUST be taken from the engine's own envelope for the same verb
  (`CommandEnvelope::move_timeline_clip(...).arguments`), not spelled by the bridge: a
  hand-written argument object is a second definition of a shape the engine publishes, and the
  two go stale independently.
- **R16s** A compiled `RenderPlan` MUST see what a compound clip DRAWS, not only the clip
  row. The plan walks the root timeline, so a clip inside a held sequence was invisible to
  it: editing one dirtied no frame, and the reuse path copied the old frames over the edit
  and reported success — a wrong file rather than a slow one. A compound clip's digest
  therefore folds in a digest over the sequence it names (its clips' own digests, frame rate
  and canvas), computed once per plan. `RenderSnapshot` learnt this first; two consumers of
  "did this change" that disagree is worse than either being blind.


- **R16** A compound clip MUST name its sequence, not embed it. A sequence is held
  once, at document level, and is drawn by any number of compound clips. The reason
  is not size alone: an embedded copy would make "the same inner timeline" and "two
  identical inner timelines" indistinguishable, so an edit inside one compound would
  silently not reach a sibling that a person made from the same sequence. Nesting is
  bounded by `MAX_COMPOUND_DEPTH` (3), and the bound is enforced by walking the
  references at validation time — from the root, carrying the ids currently being
  entered — so a cycle written by hand into a file is REFUSED rather than discovered
  when a render runs out of depth. A compound clip may sit on a visual track and MUST
  NOT sit on an audio track, because nothing about a sequence says what its sound is
  until the mix inside it is resolved.

## Data model and invariants

- A project holds ordered tracks; a track holds ordered non-overlapping clips.
- Each clip holds `start`, `duration`, optional `source_range`, and content.
- Half-open ranges: a clip occupying `[start, start + duration)` never overlaps
  its neighbour's start.
- A clip's keyframes, transitions and audio fades are measured from the clip
  start, so every edit that re-cuts a clip rebases them onto the pieces it
  produces; the rule and its acceptance tests live in
  [effects-audio/spec.md](../effects-audio/spec.md) R6a. In one sentence: a
  timeline edit never changes the picture a clip paints, and it is never refused
  because an animation no longer fits.
- Selection, viewport, drag previews and the playhead are presentation state and
  are never persisted inside the project document.
- Deleting a track requires it to be empty; a track with clips must be emptied
  first or the deletion is rejected.

## Component responsibilities and contracts

| Component | Owns |
|---|---|
| `or_core` domain | timeline model, invariants, `ChangeSet`, history |
| `or_core` application | command validation, revision checks, transactions, undo/redo |
| `or_cli` | the same commands over IPC, with identical validation |
| Flutter editor | gesture capture, drag previews, dispatching one command per gesture, rendering the paged read model |

## Errors, cancellation and recovery

- An out-of-range trim, an overlapping insert, a split at a non-interior point, a
  stale revision or a non-empty-track removal MUST be rejected with a typed error
  that names the violated condition, and must change nothing.
- An interrupted drag MUST leave state untouched.
- Undo across a save boundary MUST behave the same as before the save.
- A rejected command MUST NOT consume an undo slot.

## Performance and resources

- On a 200-clip project, `timeline.track.add` and `timeline.clip.insert` MUST stay
  at or under a p95 of 2.0 ms, and a trim/split/undo row MUST stay inside its
  documented budget, measured by `scripts/bench_quality.py` in a debug build on
  the named host class. These are regression guards for OR's own code, not
  release throughput claims.
- A budget row MUST ask CARGO whether the binary it measures is up to date
  (`--message-format=json`, `compiler-artifact.fresh`), not compare file mtimes.
  A check against the newest `.rs` under `crates/` looked rigorous and was wrong in
  both directions: a change to `or_core` that `or_render` never rebuilds made a fresh
  binary look stale, so the row self-marked UNVERIFIED after any edit anywhere and the
  gate stopped measuring; and an mtime can be set to anything by a checkout or a copy, so
  the same check could have called a stale binary fresh. A refused measurement is not a
  measurement, and a gate that always refuses is a gate that is off.
- A timeline page MUST stay well inside the 1 MiB transport frame.

## Cross-platform behaviour

Editing is platform-independent; only gesture surfaces differ (pointer and
keyboard on desktop, touch on Android, which is not a release target). No editing
requirement is satisfied by a per-platform implementation.

## Acceptance criteria

- **AC1** Insert, move, trim, split, ripple delete, duplicate and delete each
  produce the documented state through both the bridge and the CLI.
- **AC2** A split at an exact interior point yields two clips whose timeline
  durations sum to the original and whose source ranges are contiguous **in the
  order the clip plays**. At 1× forward that is the plain case: the left half
  covers `[start, start + left)` of the source and the right half continues from
  there. The rule is general, not 1×-specific: a split converts each timeline
  half's duration to source time through the clip's own `playback_rate`, so at 2× a
  one-second left half consumes two seconds of source; and a reversed clip walks
  its source backwards, so the half that plays later shows the EARLIER footage —
  the left half owns the tail of the range and the right half owns the head. A
  frozen clip holds one source time and both halves keep that range. Splitting a
  clip at any valid rate or direction MUST succeed and MUST leave the two source
  ranges covering exactly the original range, or the operation is refused with no
  state change (a refusal at a legal split point is itself the defect).
- **AC3** A ripple delete leaves later clips on other tracks untouched.
- **AC4** A group move of three clips is one undo step.
- **AC5** A stale-revision edit is rejected and changes nothing.
- **AC6** Save and reopen reproduce the edited timeline exactly, with no history
  persisted.
- **AC7** A split, trim or unfreeze of a frozen clip restores real footage
  behaviour.
- **AC8** A gesture produces exactly one revision increment.
- **AC9** Undo after a rejected command returns to the pre-command state with no
  extra history entry.
- **AC10a** Creating a sequence holds it with its trimmed name, its frame rate and
  its canvas; a blank name, one longer than the ceiling and a duplicate id are all
  refused; creating and removing are each one undo step; a sequence a compound clip
  draws cannot be removed; a compound clip naming a sequence the project lacks, or
  sitting on an audio track, is refused.
- **AC10d** A sequence's own timeline is readable where its clip was placed, and the
  two edits the window offers inside it dispatch `timeline.sequences.command`: a track
  added inside a sequence lands in the SEQUENCE and leaves the root timeline empty, and
  a clip taken out of a sequence leaves only that clip. A media clip is described by its
  FILE and never by its media id; an empty sequence and an unreadable one are different
  answers; and with no session both edits are absent rather than inert.
- **AC10c** A sequence clip copies the sequence it draws rather than its (empty)
  text, and a sequence clip with no sequence is not copied; a sequence clip pastes
  as a sequence clip on a video track. `ProjectHost::insert_timeline_compound_clip`
  places one and `ProjectHost::project_sequences` feeds the picker.
- **AC10b** A compound clip's frame is the sequence's own frame byte for byte,
  proven with a nested programme holding a text clip: the outer frame and the
  sequence rendered on its own compare equal, and the lane fails with "not a blank
  frame" when the nested branch is disabled. Placement goes through
  `timeline.clip.insert_content` with a compound content value, and `or timeline
  insert-compound` exposes it.
- **AC10** A compound clip survives a save and a load pointing at the SAME sequence,
  by id, with the inner clips it had. A clip naming a sequence that the document does
  not hold is refused when read, and a sequence that reaches itself is refused both
  where it would be written and where a hand-patched file would be read. A project
  holding no sequences writes no `sequences` key at all.

- **AC13** Every refusal of `timeline.track.add` reaches a person as a sentence
  that names the limit, and none of them collapses into one generic line. The
  command answers `TIMELINE_LIMIT_EXCEEDED` at the 257th track
  (`crates/or_core/src/timeline.rs` `MAX_TIMELINE_TRACKS = 256`),
  `TIMELINE_TRACK_ID_ALREADY_EXISTS`, `HISTORY_STORAGE_FAILURE` and
  `REVISION_CONFLICT`, and all four have a sentence in
  `projectErrorMessage`. The path that adds a track on the way to placing a clip
  (`_ensureTimelineTrack`, which exists so a media insert never answers "Add a
  compatible Video or Audio track first.") answered "The track could not be added."
  for every one of them, so the one case a person can act on — a timeline with no
  room left — read like a button that did nothing. Proven by
  `apps/or_app/test/widget_test.dart::a track a full timeline refused says why`.

- **AC34** An edit key pressed on a LOCKED track says why nothing happened. Delete
  (`⌫`/`Backspace`), split (`S`/`⌘B`), duplicate (`⌘D`), ripple delete
  (`⇧⌫`) and paste each reach a panel method whose first act was a guard that
  returned in silence on `track.state.locked`, while the same verbs' strip buttons
  are drawn DISABLED on a locked track and the right-click menu already explained
  itself (`_showLockedTrackNotice`, "This track is locked. Unlock it to edit its
  clips."). A key has no disabled state, so the guard was the only thing between the
  press and the owner, and it said nothing. Every one of those guards now raises the
  same notice, and a multi-clip delete that spans a locked track says so instead of
  dropping the locked clips from the selection and clearing the strip as if they had
  gone. Proven by
  `apps/or_app/test/widget_test.dart::an edit key on a locked track says why nothing happened`.

- **AC36** A held sequence's own canvas, frame rate and shutter are reachable from
  EVERY surface that can open it, and the shutter those surfaces draw is the one the
  renderer integrates. R16w made the three settable "wherever the sequence can be
  opened" and only the compact Inspector sheet was wired: `_EditorToolPanel` carried
  no `onEditSequenceOutput` field, so the rail's `SequenceContentsPanel` mount passed
  no `onEditOutput` and `sequence-contents-output` — the button, drawn only when its
  callback arrived — did not exist on a wide window. A person on the rail could
  rename a sequence and remove it but not say what shape it is. And the two places
  that turned the engine's ten-thousandths of a frame into words disagreed: the
  output dialog multiplied by `360 / 10_000` while the contents panel divided by a
  hundred, so a 180 degree shutter (5 000) was drawn as `50.0° shutter` on the panel
  a person opens to find out what shape their shot is. One conversion
  (`shutterDegreesOf`, `shutterAngleLabel` in
  `apps/or_app/lib/screens/sequence_output_dialog.dart`) now serves both, and the
  panel's `onEditOutput` is derived from the same fact as every other door there.
  Proven by `apps/or_app/test/widget_test.dart::the rail drill-in can restate the
  shot it is showing` and `apps/or_app/test/sequence_contents_panel_test.dart::the
  counts line states the shutter a camera would`, and by
  `scripts/ui_scenarios/sequence-output-rail.json` at 1440x900.

### R16e — a sequence is edited from inside itself

A held sequence's timeline is edited by the SAME commands that edit the root timeline, reached through one scoped verb (`timeline.sequences.command`) that names the sequence and carries one ordinary command call.

- The set of commands allowed inside a sequence is the timeline's own verbs: no media, no registries, no project rename, no undo or redo. A verb that is not in that set is refused with `TIMELINE_SEQUENCE_COMMAND_NOT_ALLOWED` before it runs.
- The set is readable where a caller has to guess it (`or_core::SEQUENCE_EDIT_COMMANDS`): `or timeline in-sequence --help` prints every id, and the refusal for an id outside it, and the refusal for an id the catalog does not hold at all, both name the id that was passed and point at that help. The JSON refusal carries the same list under `details.allowed_commands`. Every id in the set is a command `or_core::command_catalog()` holds (`timeline.sequence.settings` was in the list for six days and is a QUERY, so it answered `unknown command`).
- The inner command's schema version is OPTIONAL, and an absent one means this build's current version for that command. Stating one is still checked against the descriptor, so a wrong number is reported rather than silently corrected.
- The change is ONE history entry: undoing it restores the sequence as it was, not the sequence's individual clip operations. The inner handler's history is discarded because it names indices in a timeline that is not the root one.
- The root timeline is untouched by an edit inside a sequence, and the document's revision moves once per scoped command.
- The edited registry is validated BEFORE it is installed. Every held sequence is walked for nesting depth and cycles from ITSELF, not only from the root, because a sequence can now be filled before anything draws it.
- A sequence that does not exist is refused with `TIMELINE_SEQUENCE_NOT_FOUND`.
- A scoped edit the engine REFUSES MUST say why, in the engine's own words. Every door into a held sequence answers `null` when the edit landed and a SENTENCE when it did not, so the panel prints what the engine said rather than one fixed line per button: before this, `_addSequenceTrack` and its seventeen siblings answered a bare `bool` and the panel printed "That track could not be added to the sequence." for a duplicate track id, a full timeline, a stale revision and a track that no longer existed alike.
- What was written inside a sequence MUST be READABLE from the same surface that wrote it. `or timeline sequence-timeline --id SEQUENCE_ID` answers `project.sequence.timeline` — rate, canvas, shutter, every track and every clip — because before it existed the CLI could create a sequence, add a track inside it and fill it, and only the window could see the result (`or timeline sequences` answers a summary). Every id `or_core::query_catalog()` publishes is reachable from a CLI verb, checked against the catalog rather than against a list written in the test.

### R16f — a sequence can be made where it is needed

A person placing a sequence clip in a project that holds no sequence is offered the making of one, rather than being told to go elsewhere and create it.

- The window's creation verb takes a name and the sequence's own frame rate and canvas. Both sides of the canvas are the caller's: a bridge default would be a second definition of the shape a sequence has, and the CLI already states one.
- A blank or whitespace-only name is refused at the control as well as by the engine, so the refusal is visible before a round trip rather than only after one.
- After the creation the list is RE-READ rather than appended to locally, because the engine trims the name and chooses the id: a row the window invented would disagree with the one the project holds.
- Removing a sequence from the window obeys the same rule the verb does: a sequence a compound clip still draws is refused, and the refusal reaches the person as a sentence.
- A project whose list cannot be read at all is said to be unknown, which is a different answer from "this project has no sequences".

### R16g — what a sequence holds is readable where it was placed

A compound clip occupies one block on the timeline, and the timeline it draws is a work the person authored and cannot see. The window answers what the clip contains, from the clip itself.

- The read is the sequence's WHOLE timeline, clips and track state included. A summary is what a picker needs; an editor draws tracks and clips.
- A clip is described by what a person recognises: a media clip by its FILE, a title or caption by the words it carries, a compound clip by the sequence it draws. A media id may not appear, because it is an identifier the person never wrote.
- An empty sequence says it is empty. A sequence that could not be read says it could not be read. The two are different answers, and drawing the first for the second hides a real problem.
- A locked track says it is locked: that is a fact which changes what the person can do next.
- The contents are not a SECOND editor. The two edits the panel offers — adding a track inside the sequence and taking a clip out of it — are dispatched through `timeline.sequences.command`, so the validation, the capacity bounds and the undo entry are the timeline's own.
- The panel deliberately does not offer the SPATIAL half: no move, no trim, no ripple. Those are answers to "where", and where is a question only a timeline lane can put to a person; a list of rows with durations has no playhead to ripple from and nothing to snap to.
- An empty sequence offers the way past the empty state rather than only stating it.
- A track's id inside a sequence is the ENGINE's to mint, not the window's: the window never shows the id and two windows racing would each believe they had picked a fresh one.
- The two edits are absent rather than inert with no session, the same rule every other control in this window follows.
- A compound clip offers this from its own menu, and only a compound clip does: a media clip's contents are its file and a title's are its words, both already on the block.

- **R16m** Exactly ONE place MUST decide which timeline a timeline command addresses, and
  that decision MUST be a VALUE rather than a spelling of the call. The value names either
  the project's own timeline or a sequence the project holds; it is not carried on every
  command, because a scope is a property of a timeline command and a `media.add` cannot
  happen inside a shot. The one place is `ProjectSession::dispatch_timeline_command`; the
  JSON verb `timeline.sequences.command` parses its arguments and then hands over to it, so
  a surface that reaches the scope by a different spelling cannot reach different rules. A
  second mapping table between the window and the engine MUST NOT exist: the panel holds one
  target, the shell derives it from the one fact that decides it (whether a sequence is
  open), and the engine's scope type is the only one that names a command.
- **R16n** A scoped edit MUST be refused when the caller's revision is stale, with the same
  refusal a root edit gets. A scoped verb that reads the revision from the session at call
  time cannot refuse, and the consequence is not a degraded edit but a lost one: two windows
  on one project edit the same sequence, both succeed, and the loser silently overwrites the
  winner. `expected_revision` is therefore a parameter of every scoped verb, exactly as it is
  of every root verb, and the window passes the read model it is showing.
- **R16q** A scoped edit MUST resolve its clip inside the timeline its scope names, and MUST
  refuse a clip that is not there. A scope and a clip id are two independent arguments, so a
  caller can pair one shot's scope with another shot's clip; the correct answer is
  `TIMELINE_CLIP_NOT_FOUND`, not "edit whichever timeline holds a clip with this id". Without
  the refusal, `scope` would be a label rather than a boundary.
- **R16t** The timeline panel MUST know which timeline it is drawing, as ONE value, and MUST
  NOT offer a control whose only outcome is a refusal at that level. A held sequence has no
  markers (a marker can only be recorded on the project's own timeline) and cannot hold a
  compound clip that names another sequence beyond the depth limit, so those two controls are
  ABSENT inside a sequence rather than disabled, OR they MUST reach a scoped verb that can
  honour them at that level. Which of the two depends on whether the verb exists: a marker has
  none (recording one demands the project's own timeline) and a compound clip has none beyond
  the depth limit, so both are absent; a title, a split and a ripple-delete DO have scoped
  doors, so they reach them. What is never allowed is a control that would run against the
  ROOT timeline while the panel is drawing a sequence. The value is derived from the one fact
  that decides it, never stored, so it cannot fall out of step with what is on screen; and it
  MUST compare by value, because a guard that asks "is this still the timeline I started
  editing" answers *no* for every edit if two spellings of one scope are not equal.
  The four SPATIAL clip edits — move a set, slip, roll, slide — are scoped for a reason
  stronger than the others: each reads the neighbours on either side of the clip, so a root
  verb reached from inside a shot moves a ROOT clip against ROOT neighbours. That is not a
  refusal and not a stray row — it is a plausible-looking edit to the wrong timeline, which
  is the kind a person finds in the file rather than on the screen. Every one of them
  therefore names a scoped door, and those doors take the engine's own argument shape (the
  roll takes ONE clip id because the engine finds the adjacent pair; a door that asked for
  two ids would be a second definition of which boundary is meant).
  A control that changes what a clip IS — reverse, freeze, playback rate — is gated to the
  ROOT rather than given a scoped door, because a held sequence can only hold a text or a
  compound clip through any door the product offers: there is no media inside a sequence to
  reverse, so a scoped door for it would be a door nothing can walk through. A control that
  COPIES a clip is not gated, because Duplicate must work at both levels — and it must pick
  its door from the clip's kind rather than by elimination, which is how a compound clip came
  to be offered to the text editor and refused by name on the button.

**R16u.** A marker MUST be addable at whichever timeline the panel is drawing, and a sequence
MUST carry its own markers in the answer that describes it.

* `timeline.marker.add` is one of the verbs a sequence may run (`SEQUENCE_EDIT_COMMANDS`), so the
  engine has always allowed a marker inside a held sequence.
* The bridge had no scoped marker verb and the sequence view carried no markers, so the window
  hid **Add marker at playhead** at that level and drew none — justified by a comment citing
  "`CompositionFrame::record` refuses a timeline that is not the project's own", a type that
  exists nowhere in this tree. A control was missing for a rule the engine does not have.
* The view therefore carries `markers`, and the panel's control is gated on the callback rather
  than on the level: a level that can mark is a level that offers the control.
* An empty marker list is a real ANSWER ("this sequence holds none") and MUST NOT be confused
  with a level that cannot carry markers — a `null` page would hide the control the level just
  gained.
* Every clip KIND the level offers a track for MUST have a door that can put one on it. A
  sequence can hold a title and a caption — `(Text, Text)` and `(Caption, Caption)` are two of
  the four legal pairs — and the panel lists both track kinds, so a level that can create a
  caption track and offer nothing to put on it is offering a track a person cannot use.

**R16w.** The three values a held sequence states about its own OUTPUT — canvas, frame rate and
shutter — MUST be settable wherever the sequence can be opened.

* All three are read by the nested programme the renderer builds, so all three are values the
  renderer APPLIES; R16a1 says a value a sequence holds must be one the renderer applies, and
  this is the other half of that rule: a value it applies must be one a person can state.
* Before this, a sequence made from the window was created at 24/1 and 1920×1080 and could never
  be anything else, and its shutter could only be set from the terminal. A window that can make a
  sequence and cannot say what shape it is makes one kind of sequence.
* The three are asked for TOGETHER, because they answer one question — "what is this shot?" — and
  a person who came to change the shutter must not have to restate a rate to keep it.
* A half-stated canvas or rate is REFUSED rather than defaulted: the other half would be a number
  nobody typed. A value left blank means "leave it alone", which the engine already spells as an
  absent key.
* The shutter is stated in DEGREES and converted once, at the door: 360 degrees is one frame
  interval, so 180 degrees is 5 000 ten-thousandths. A dialog that showed the engine's number
  divided by a hundred called a 180 degree shutter "50", which is the kind of wrong that reads
  as a broken field rather than as a unit mistake.

**R16z.** A render that keeps itself current MUST be driven by a process a person starts, never by a
timer inside the window.

* The window's poll re-reads the ledger and never begins an encode: a writer nobody is watching is
  worse than a stale row. That refusal is correct and stays.
* It does not cover a process someone STARTED, which they can see, stop and schedule. `or composition
  serve --project P --attach D [--interval N] [--once]` runs the SAME `refresh --auto` sweep on a
  cadence and re-enters this binary so the render goes through the one handshake that has the
  attached encoder.
* Each sweep MUST read a fresh ledger. An in-memory copy would miss a link recorded while the
  watcher slept AND would disagree with the file after any outside edit — the exact situation the
  verb exists for.
* `--once` MUST exist for a scheduler: a cron entry wants one sweep and an exit code, not a loop.
* A sweep that FAILED MUST be reported, never read as a sweep that found nothing. Reading a missing
  `refreshed` as zero made a bogus `--attach` answer "No watched render needed one" — a watcher
  quietly doing nothing while the person believed it was watching.

**R16y.** A verb MUST NOT demand a precondition it has not yet needed.

* `or composition refresh` required `--attach` before it read the ledger, so the commonest use of
  the verb — asking a project whether any render needs redoing — refused for want of an attached
  window on a project with nothing to refresh, while every sibling verb in the family accepts
  `--project` alone.
* The precondition is a REAL one: driving a render needs the app. The defect is its POSITION. A
  precondition checked at the top of a function is demanded by every call, including the ones that
  never reach the work it guards.
* The rule is about the answer as well as the check: "nothing to do" MUST be answerable without
  the app, and an app MUST be demanded at the first link that actually has a render to do.
* This is invisible to any lane that already supplies what the defect demanded — which is why the
  no-op path needs its own lane, and not only the render path.

**R16y2.** A noun's help, its refusals and its dispatch table MUST be one surface, and a verb the
program accepts MUST be documented.

* `or motion` accepted twelve verbs and its no-action sentence named two; `or effects` accepted six
  and its sentence named two; and `or motion publish` — validate, save to the library, render,
  import and insert in one call — was dispatchable and documented **nowhere**, so `or motion
  publish --help` answered "no help for" a verb the program runs.
* The existing lane compared help against refusal and missed all three, because both had drifted
  the SAME way: a verb present in neither is invisible to a comparison of the two.
* Every sentence about a noun's surface MUST be built from ONE table, and the table is the
  dispatch table's own list. A refusal written out by hand beside a match written out by hand is
  two lists that will disagree.
* A lane MUST assert in BOTH directions: every dispatchable verb appears in the noun's help,
  answers help about itself, and is named by the no-action refusal. The lane's verb list is part
  of the specification, so a verb added without help fails rather than being quietly listed.
* The rule covers EVERY noun with an action list, not the one where the defect was found. An
  audit after the first fix found five more: `or project`, `or media`, `or workspace`,
  `or export` and `or assets`, each naming a subset of what it accepted — `or workspace` showed
  two of six.

**R16aa.** A render a surface starts MUST be a job, and a job MUST be able to say how far it has
got and to be stopped.

* The motion sweep already had a cancel flag, but only its own failure path could raise it: a caller
  that wanted to stop could only stop by failing. The cancellable entry raises it **between
  frames**, never mid-frame, so the frame being drawn is finished into the visitor, which then
  refuses the next one.
* A cancelled sweep MUST answer a cancellation, not a raster error. "Somebody asked me to stop" and
  "the canvas could not be drawn" lead a surface to different sentences, and a cancellation reported
  as a defect sends a person looking for a bug that is not there.
* The frame total MUST be available before the first frame is drawn, from the same function that
  decides it. A caller deriving it again would be a second copy of the rounding rule that decides
  whether a partial final frame is drawn.
* Progress MUST be reported **after** the frame lands in the encoder. A bar that runs ahead of the
  work is a bar nobody can trust.
* A render job MUST be its own kind rather than another export: a row's progress must not wait
  behind an unrelated encode in a fairness bucket that does not know the difference.
* The job body MUST be the same function a hand-run refresh goes through, given a sink. A second
  implementation would be a second set of rules about digests, dependency reads and ledger writes,
  and the two would disagree the first time either grew one.

**R16x.** Which items the timeline lane's add menu draws MUST be decided by ONE rule, and an item
MUST be drawn exactly when the screen handed that lane a handler that can honour it.

* The same mistake has now been made three times in three shapes: a control ABSENT at a level
  that could honour it (a marker inside a sequence, excused by a type that does not exist in
  this tree), a control that reached the ROOT while the panel drew a shot (the marker menu, and
  every clip edit before the scope existed), and a control present but inert with no session.
  All three are one sentence, and a sentence that lives in a widget is a sentence that gets one
  branch at a time — which is why the rule is a function with its own lanes.
* The rule MUST be about HANDLERS, not about kinds. "May a sequence hold a caption?" is the
  engine's question — `(Caption, Caption)` is one of the four legal pairs — and a menu that
  re-derived it would be a second copy of that answer, which is how the caption control came to
  be hidden at a level the engine has always allowed.
* Two items genuinely cannot be scoped and MUST stay root only, each for its own reason: a
  compound clip inside a shot would nest one level past `MAX_COMPOUND_DEPTH`, and a subtitle FILE
  belongs to the project while neither of its verbs takes a track.
* The dividers MUST follow the items: a menu whose last divider leads to nothing is a menu that
  says something else was once there. A lane draws no plus button at all when nothing is offered,
  because a button that opens an empty menu is worse than no button.

**R16v.** A sequence's NAME MUST be changeable after it is created, by the same rule that
governs a name at creation.

* A name is what a person picks a shot by. A name typed once and never editable means a project
  whose first guess was wrong holds "Shot A", "Shot A" and "Shot A", and a picker cannot tell
  them apart — the sequence's id is unique but is never shown.
* A name has nothing to do with what a sequence DRAWS, which is why it is the one property that
  can change without touching the timeline, the registry's validity or anything the renderer
  reads. It is therefore also the only sequence property with no scoped-editing question
  attached: `timeline.sequences.rename` acts on the registry, not inside a timeline.
* The refusal for a bad name MUST be the one creation already answers
  (`TIMELINE_SEQUENCE_NAME_INVALID`), read from the same place, so a name that could be created
  can be renamed to and one that could not is refused with the sentence that says what a name
  has to be. A different sentence per verb would be two rules about one word.
* A name MUST be trimmed, as it is at creation, so `"  Opening shot  "` and `"Opening shot"` are
  one name rather than two that look alike in a list.
* Two sequences MAY share a name. A name is not an identifier here, and treating it as one would
  refuse a legitimate project; the picker disambiguates by what a sequence holds.
* The rename MUST be one undo step that restores the previous name, like every other edit.

## Test mapping

| Criterion | Check | Kind |
|---|---|---|
| AC1 | `crates/or_core/src/application/tests/{clips,tracks,trim,markers}.rs`; `crates/or_cli/tests/commands.rs` | unit + integration |
| AC36 | `apps/or_app/test/widget_test.dart::the rail drill-in can restate the shot it is showing` — 1440x900, the drill-in reached through the compound clip's own menu, `sequence-contents-output` must be drawn, and a shutter alone must reach `setSequenceOutput` as `('sequence-shot', null, null, null, null, 2500)`. **Proven red** by deleting the rail's `onEditSequenceOutput` wiring: `Found 0 widgets with key [<'sequence-contents-output'>]`. `apps/or_app/test/sequence_contents_panel_test.dart::the counts line states the shutter a camera would` — 5 000 basis points must read `180.0° shutter` and zero must read `closed shutter`; **proven red** by restoring `/ 100`: `Actual: '0 track(s) · 0 clip(s) · no canvas · no rate · 50.0° shutter'`. `scripts/ui_scenarios/sequence-output-rail.json` drives both through the real window at 1440x900 — before the wiring it failed `step 16 (expect) not_found: {'key': 'sequence-contents-output'}`, and after it the counts line reads `0 track(s) · 0 clip(s) · 1920x1080 · 24/1 fps · 180.0° shutter` in the semantics tree | widget + journey |
| AC34 | `apps/or_app/test/widget_test.dart::an edit key on a locked track says why nothing happened` (delete, split, duplicate, ripple delete and a shift-selected set on a locked track). **Proven red** by restoring the silent guard: `Expected: at least one matching candidate / Actual: _TextWidgetFinder:<Found 0 widgets with text "This track is locked. Unlock it to edit its clips.">` | widget |
| AC13 | `apps/or_app/test/widget_test.dart::a track a full timeline refused says why` (a media insert on a timeline whose next track the engine refuses with `TIMELINE_LIMIT_EXCEEDED`). **Proven red** by restoring the generic line: `Expected: no matching candidates / Actual: _TextWidgetFinder:<Found 1 widget with text "The track could not be added.">` | widget |
| AC2 | `crates/or_core/src/application/tests/trim.rs` (split at an interior point) | unit |
| AC3 | `crates/or_core/src/application/tests/clips.rs` (ripple delete scope) | unit |
| AC4 | `crates/or_core/src/application/tests/clips.rs` (group move = one history entry) | unit |
| AC5 | `crates/or_core/src/application/tests/history.rs`; `crates/or_ipc/tests/live_host.rs` | unit + integration |
| AC6 | `crates/or_core/tests/project_storage.rs::application_timeline_commands_save_reopen_exactly_and_do_not_persist_history` | integration |
| AC2 | `crates/or_core/src/application/tests/clips.rs::timeline_clip_split_partitions_exactly_and_restores_history`, `::splitting_a_clip_at_another_speed_advances_the_source_range_by_the_rate`, `::splitting_a_reversed_clip_gives_the_right_half_the_earlier_source` | unit |
| AC7 | `crates/or_core/src/application/tests/clips.rs` (freeze keeps `source_range`) | unit |
| AC8 | `crates/or_core/src/application/tests/history.rs` | unit |
| AC9 | `crates/or_core/src/application/tests/history.rs` | unit |
| R9, R10, R11 | `apps/or_app/test/shortcut_sheet_test.dart`, `apps/or_app/test/widget_test.dart`, `scripts/ui_scenarios/compact-editor-journey.json` | widget + journey |
| R12 | `crates/or_core/src/application/tests/queries.rs` (bounded page); `crates/or_app_bridge/src/api/project.rs::media_display_name_tests` (a file URI, a percent-escaped name, a raw path on either separator, a source with no name) and the clip page view test asserting `media_name`; `apps/or_app/test/widget_test.dart` "a clip whose media sits on an unloaded library page still names its file" | unit + widget |
| R16h | `crates/or_app_bridge/src/preview.rs::shutter_integration_tests::an_export_of_a_compound_clip_draws_the_sequence_it_names` — asks for the frame through `RenderResources::render_integrated` with the export's own arguments (the output size, `fail_on_decode_error`, packed pixels, transparent background) and requires the result to be the sequence's own frame BYTE FOR BYTE, plus a non-blank ink test. The sequence is also drawn through the same door, so a difference can only come from the nesting. **Proven red** by disabling the nested branch: `an export of a compound clip must be the sequence's own frame`, followed by `EXPORT_MEDIA_DECODE_FAILED — the media source file does not exist`, which is what exporting the placeholder source looks like | unit |
| R16i | `crates/or_app_bridge/src/preview.rs::shutter_integration_tests::a_compound_clip_longer_than_its_sequence_draws_the_background` — a compound clip of three seconds naming a one-second sequence, asked for a frame at two seconds, through `render_integrated`: no ink, and every alpha zero, so an export over transparency gains no mystery surface where the sequence ran out | unit |
| R16j | `crates/or_app_bridge/src/preview.rs::shutter_integration_tests::a_chain_at_the_depth_limit_is_refused_before_the_project_is_asked` — calls `resolve_sequence_program` at `or_core::MAX_COMPOUND_DEPTH` with a query closure that PANICS if invoked, and requires `PREVIEW_SEQUENCE_TOO_DEEP`, so the lane proves the refusal AND its ordering. **Proven red** by disabling the guard: `the depth guard must refuse before the project is asked` | unit |
| R16k | `crates/or_app_bridge/src/api/timeline.rs::sequence_edit_verb_tests::a_title_inserted_inside_a_sequence_lands_in_the_sequence_and_not_the_root` (the verb lands a text clip in the sequence AND leaves the root timeline empty); `apps/or_app/test/sequence_title_insert_test.dart` (3 widget lanes: a text track offers the button and it names that track; no text track means no button, with the add-track buttons still on screen; a title appended to a filled sequence starts at the end, not at zero). **Proven red** two ways: the CLI verb pointed at an empty sequence id, and the button suppressed — both make the lanes name what is missing | unit + widget |
| R16k (the words) | `apps/or_app/test/title_text_dialog_test.dart` (3 lanes: the typed words are the answer and are trimmed; a blank or whitespace-only field leaves Add disabled; backing out answers null, which is not the same as a blank title) | widget |
| R16l | `crates/or_app_bridge/src/preview.rs::shutter_integration_tests::a_title_written_inside_a_sequence_is_what_the_compound_clip_draws` — creates a sequence, adds a text track and a title INSIDE it through the scoped verb, places a compound clip, loads the programme, then requires the nested programme to hold a text clip, the frame to carry ink, and the frame to equal the sequence drawn on its own BYTE FOR BYTE. **Proven red** by routing the nested layout back through `lay_out_tracks`: `the programme loads: PreviewError { code: "PREVIEW_QUERY_FAILED", message: "timeline track was not found" }` — the sentence a person would have seen. The same lane then renders through `render_integrated` with the export's arguments and requires ink plus byte equality, so the EXPORT door is covered by the same fixture | unit |
| R16m (the canvas) | `crates/or_core/src/render_snapshot.rs::tests::resizing_a_held_sequence_moves_the_snapshot` — one document, the same clips, only the sequence's canvas resized; the root clip's digest is unchanged and the whole digest moves. **Proven red** before the fix: both digests were `90c1924e…` | unit |
| R16m (the consequence) | `crates/or_app_bridge/src/preview.rs::an_edit_inside_a_sequence_makes_a_delivery_stale` — a real file and a real delivery record, then a title rewritten through the scoped verb; the record matches before the edit and does not after, while the ROOT clip's digest is unchanged. **Proven red** by removing the sequence walk: `an edit inside a sequence must stop the delivery being reused` | unit |
| R16m | `crates/or_core/src/render_snapshot.rs::tests::{rewriting_a_clip_s_words_moves_the_snapshot, pointing_a_compound_clip_at_another_sequence_moves_the_snapshot, editing_a_held_sequence_moves_the_snapshot}` — each reads ONE document before and after an edit, asserts the project id is unchanged, and asserts the CLIP's own digest moved. **Proven red** three times by reverting the fix: the first version of these lanes passed against the defective digest because the two fixtures minted two project ids, so the projection was rewritten to compare one document with itself | unit |
| R16n (a compound is measurable) | `crates/or_app_bridge/src/preview.rs::shutter_integration_tests::a_sequence_inside_a_sequence_is_drawn_two_levels_deep` asserts, on the programme `add_clip` built, that the laid-out compound clip's `source_dimensions` equals the size of the sequence it draws. **Proven red** by restoring `source_dimensions: None`: `left: None` against `right: Some((320, 180))` | unit |
| R16n | `crates/or_app_bridge/src/preview.rs::shutter_integration_tests::a_sequence_with_no_canvas_is_drawn_at_the_size_of_its_biggest_clip` — a canvas-less sequence holds one 1280×720 clip and is sized 1280×720; an export bound still shrinks it; a sequence of titles with no video clip falls back to the blank size. **Proven red** by restoring the `MAX_BLANK_*` fallback: `left: (640, 360)` against `right: (1280, 720)` | unit |
| R16o | `crates/or_core/src/application/tests/sequences.rs::a_sequence_a_held_sequence_draws_cannot_be_removed` — an inner sequence holds a compound clip naming an outer one, nothing on the root names either; removing the outer is refused `TimelineSequenceInUse`, and removing the inner (which nothing draws) still succeeds. **Proven red** by restoring the root-only scan: the removal returned `changed: true` | unit |
| R16a (two levels) | `crates/or_app_bridge/src/preview.rs::shutter_integration_tests::a_sequence_inside_a_sequence_is_drawn_two_levels_deep` — an outer compound clip on the root, a middle sequence holding a compound clip, an inner sequence holding a title; built through the public commands all the way down. Requires the nested programme two levels in to hold the text clip, the frame to carry ink, and the frame to equal the inner sequence drawn alone BYTE FOR BYTE. **Proven red** by advancing the recursion depth by two: `PREVIEW_SEQUENCE_TOO_DEEP` | unit |
| R16a (sequence shutter) | `crates/or_core/src/application/tests/sequences.rs::a_sequence_can_state_its_own_shutter` — `timeline.sequence.set_shutter` run inside a sequence lands, the held timeline reports 5 000 bp, and the value survives `encode_project`/`decode_project`. **Proven red** by removing the verb from `SEQUENCE_EDIT_COMMANDS`: `TimelineSequenceCommandNotAllowed`. The engine half is `crates/or_app_bridge/src/preview.rs` carrying `view.shutter` into the nested programme instead of `ShutterInterval::default()` (CLOSED) — the renderer integrates a nested programme's window, so the default drew an open-shutter shot with none | unit |
| R16a1 | `crates/or_core/src/application/tests/sequences.rs::{a_sequence_cannot_be_told_to_set_an_output_stage, a_sequence_can_state_its_own_shutter, a_sequence_can_resize_and_re_rate_itself}` and `crates/or_core/src/project_document.rs::tests::a_sequence_that_states_an_output_stage_cannot_be_written` — the two refused values and the three admitted ones, each proven red by its own sabotage (removing a verb from `SEQUENCE_EDIT_COMMANDS` twice, deleting the registry check) | unit |
| R16a (sequence output stage) | `crates/or_core/src/application/tests/sequences.rs::a_sequence_cannot_be_told_to_set_an_output_stage` (a track add inside the sequence still lands, then `timeline.master.set` is refused with `TimelineSequenceCommandNotAllowed` — proven red by adding the verb to `SEQUENCE_EDIT_COMMANDS`) and `crates/or_core/src/project_document.rs::tests::a_sequence_that_states_an_output_stage_cannot_be_written` (a held timeline carrying a −600 mdB master is refused by `validate_sequence_registry` while the root carrying one is fine — proven red by deleting the check) | unit |
| R16a (nested shutter budget) | `crates/or_app_bridge/src/preview.rs::shutter_integration_tests::two_open_shutters_beyond_the_budget_are_refused_by_their_own_code` — the widest outer shutter over a sequence at the widest must be refused with `SHUTTER_NESTING_TOO_COSTLY` and the number 1 332 in the message, and 180° over 180° (36) must still be ALLOWED, or the budget would refuse the case it was sized to admit. **Proven red** by disabling the comparison: `36 x 36 samples must be refused, not drawn`. The cost function was wrong on its first try — it answered 72 by multiplying only the outer samples, missing that each outer sample redraws the inner programme in full | unit |
| R16a (sequence routing) | `crates/or_app_bridge/src/preview.rs::sequence_audio_tests::a_sequences_own_bus_routing_survives_the_flattening` — an inner audio track sending 40% pre-fader to a bus, flattened through a compound clip whose OUTER track feeds a different bus at 90% post-fader; the flattened clip keeps the inner bus, the inner amount and the inner tap point. **Proven red** by restoring the outer routing: `left: Some(BusId(65136f68…))` against `right: Some(BusId(faeb7512…))` | unit |
| R16s (a plan sees a sequence) | `crates/or_core/src/application/tests/plan.rs::an_edit_inside_a_sequence_dirties_the_frames_its_compound_clip_covers` — a sequence holding a title, a compound clip drawing it for four seconds on an otherwise empty root; retype the title inside the sequence and require `dirty_frames` to equal exactly the 120 frames the compound clip covers. **Proven red** without the fold: `left: []` against a 120-frame list, which is the reuse path copying old frames over the edit | unit |
| R16a (two levels of sound) | `crates/or_app_bridge/src/preview.rs::shutter_integration_tests::a_sequence_inside_a_sequence_hands_its_sound_up_twice` — an inner AUDIO clip, a middle video track at −600 mdB, a root video track at −600 mdB; the flattened clip reaches the root mix exactly once with −1200 mdB. **Proven red** by advancing the recursion depth by two, which is what a flatten that stopped one level short looks like: `PREVIEW_SEQUENCE_TOO_DEEP` | unit |
| R16p | `crates/or_app_bridge/src/api/project.rs::a_compound_clip_carries_its_sequence_name_and_not_only_its_id` (the field carries `Shot A` and still carries the id; a sequence the project lacks answers none) plus `apps/or_app/test/sequence_clip_label_test.dart` (2 widget lanes: the panel shows `Shot A`; a dangling reference shows `Sequence`; neither shows the UUID — **proven red** by `sequence_name: None` in the builder: `left: None / right: Some("Shot A")`) | unit + widget |
| R16q | `crates/or_app_bridge/src/preview.rs::a_muted_tracks_clip_does_not_lengthen_the_export` — an audible clip at 20 s makes `content_end` 22 s; muting the only track leaves it `None` rather than 22 s | unit |
| R16r | `crates/or_app_bridge/src/api/timeline.rs::sequence_edit_verb_tests::{a_clip_moved_inside_a_sequence_moves_inside_the_sequence, a_clip_trimmed_inside_a_sequence_is_trimmed_inside_the_sequence}` — a clip moved to 10 s reads back at 10 s, a clip whose out edge is trimmed to 2 s is 2 s long, and the ROOT timeline stays empty in both. **Proven red** by sending the move a hand-spelled argument object: `left: 0` against `right: 10`. Plus `apps/or_app/test/sequence_clip_edits_test.dart` (4 widget lanes: the row offers a move and two trims; the move names the clip and its current start; the trims name `start`/`end`; absent without a session) and `apps/or_app/test/clip_time_dialog_test.dart` (7 lanes: whole seconds, fractions reduced, three decimals exact, `1.2345` refused rather than truncated, the initial shown as seconds ROUNDED DOWN, garbage refused in place, a negative start refused by its own sentence) | unit + widget |
| R16a, AC10a | `crates/or_core/src/application/tests/sequences.rs` (six lanes: name/rate/canvas, a name it cannot show, one undo step each, a sequence a clip draws, a missing sequence, an audio track); `crates/or_cli/tests/semantic_cli.rs::timeline_sequences_are_created_listed_and_removed`; `apps/or_app/test/project_error_message_test.dart` (the three refusals read as sentences) | unit + CLI + widget |
| R16c, AC10c | `apps/or_app/test/sequence_clip_paste_test.dart` (both lanes proven red by disabling the compound clipboard arm) | widget |
| R16b, AC10b | `crates/or_app_bridge/src/preview.rs::a_compound_clip_draws_the_sequence_it_names` (byte identity, proven red by disabling the nested branch); `crates/or_cli/tests/semantic_cli.rs::a_compound_clip_can_be_placed_and_is_refused_when_it_names_nothing` | unit + CLI |
| R16g | `crates/or_app_bridge/src/api/timeline.rs::sequence_edit_verb_tests` (two lanes: a track added inside a sequence lands in the SEQUENCE and leaves the root empty; a clip removed from a sequence leaves only that clip — the removal lane proven red by driving it with `timeline.clip.remove`, which is not a verb, and which the door refused); `crates/or_app_bridge/src/api/timeline.rs::sequence_timeline_read_tests` (two lanes: a sequence's own timeline is readable with the tracks inside it — proven red by driving the lane with a verb the sequence may not run, which the engine refuses with "that command cannot be run inside a sequence"; a sequence the project lacks is refused rather than answered empty); `apps/or_app/test/sequence_contents_panel_test.dart` (seven widget lanes: a media clip is named by its file and never by its id, a title shows the words written, an empty sequence says so, the counts state what it holds, a failed read names the reason instead of looking empty, a locked track says it is locked, a nested compound names the sequence it draws, an empty sequence offers the way past it, a clip can be taken out of the sequence, and with no session the edits are absent rather than inert) | unit + widget |
| R16f | `crates/or_app_bridge/src/api/timeline.rs::sequence_verb_tests` (three lanes: a made sequence is one the project lists with the canvas it was made with, a name/rate/canvas the engine cannot show is refused and nothing is stored, a sequence nothing draws is removed — the canvas lane proven red by making the verb use a fixed 1920x1080); `apps/or_app/test/sequence_name_dialog_test.dart` (three widget lanes: a padded name is trimmed, Create is disabled until there is a name, Cancel answers nothing) | unit + widget |
| R16e | `crates/or_core/src/application/tests/sequences.rs` (five lanes: a sequence filled from inside itself and the root left empty, one undo step per inner edit, a registry verb refused before it runs, a missing sequence, a self-containing sequence refused from inside and nothing landed — all proven red by disabling the verb allow-list, the root restore, and the per-sequence walk in turn); `crates/or_cli/tests/semantic_cli.rs::a_sequence_can_be_filled_without_leaving_the_sequence`; `crates/or_cli/tests/commands.rs::the_sequence_command_list_is_printed_where_a_caller_can_read_it` (the allow-list against `command_catalog()`, the ids printed by `or timeline in-sequence --help`, the two refusals naming the id that was passed, and `details.allowed_commands` — **proven red** by removing the help block: `does not print ["timeline.track.add", …]`, and by removing the refusal wrapper: `the refusal does not name the id that was passed: unknown command`); `crates/or_cli/tests/commands.rs::every_read_the_engine_publishes_is_reachable_from_the_cli` (**proven red** by renaming the query id in the dispatch: `these query ids are published by the engine and named by no CLI verb … ["project.sequence.timeline"]`); `crates/or_cli/tests/semantic_cli.rs::a_sequence_can_be_filled_without_leaving_the_sequence` reads the filled sequence back through `or timeline sequence-timeline` in both JSON and text — **proven red** by dropping the clip lines from the text renderer: `the clip: Sequence …` | unit + CLI |
| R16, AC10 | `crates/or_core/src/project_document.rs::a_compound_clip_keeps_its_sequence_across_a_save_and_a_load` (a compound clip resolves to the same inner clip id after a round trip, and an empty registry writes no key), `::a_compound_clip_naming_a_missing_sequence_is_refused`, `::a_sequence_that_contains_itself_cannot_be_written` (the encoder refuses it, and a hand-patched file is refused by the reader through the same walk) | unit |
| R16m | `crates/or_app_bridge/src/api/timeline.rs::sequence_edit_verb_tests::a_scoped_edit_from_a_stale_window_is_refused_rather_than_applied` and `crates/or_core/src/application/tests/sequences.rs` (the five scoped lanes) — the first proves the scope's revision rule, and the core lanes prove the same body serves both doors. **Proven red** by restoring the defect (reading the revision from the session): `a stale window must not be allowed to write`. Routing `TimelineScope::Sequence` into the root table fails 10 lanes | unit |
| R16n | same lane — the refusal is `REVISION_CONFLICT`, which the window turns into "refresh before trying again", and the lane also asserts the refused edit changed nothing | unit |
| R16t | `apps/or_app/test/timeline_sequence_view_test.dart` (nine lanes) — the target rule from the one fact, two spellings of one scope comparing equal, and the reshaped sequence keeping each clip attached to its track; the panel's own 10 lanes in `sequence_contents_panel_test.dart` cover the hidden controls | widget |
| R16e (a refused scoped edit says why) | `apps/or_app/test/widget_test.dart::a track the sequence refused says what the engine said` — a `timeline.track.add` inside a held sequence refused with `TIMELINE_TRACK_ID_ALREADY_EXISTS` must reach the person as the table's sentence ("The project already has a track with that ID…") and must NOT read as the old generic line; **proven red** by restoring the shell's `'That track could not be added to the sequence.'` for every failure: `Expected: exactly one matching candidate / Actual: Found 0 widgets with text containing already has a track with` | widget |
| R16u | `the_marker_control_follows_what_the_level_can_do`; `a_sequence_carries_its_own_markers_and_no_buses`; `a_marker_added_from_a_drill_in_lands_in_the_sequence` |
| R16u (caption door) | `a_caption_inserted_inside_a_sequence_lands_on_its_caption_track`; `a caption track offers a caption and not only a title`; `a sequence with no caption track offers no caption button` |
| R16aa | `crates/or_render/src/motion.rs::cancellation_tests` (a cancelled sweep stops before its first frame and answers `Cancelled`; the same call with the flag down draws every frame and the published count matches) and `crates/or_app_bridge/src/preview.rs::a_composition_render_reports_progress_and_can_be_stopped` (start → cancel → poll through the production submit path; **proven red 4/4** by disconnecting the cancel → `a render still in progress when its cancel was accepted must end cancelled, not Succeeded`) | unit + integration |
| R16y2 | `crates/or_cli/tests/commands.rs::every_dispatchable_verb_is_documented` (per verb: the noun names it, it answers its own help, and the no-action sentence names it; **proven red** by deleting `publish`'s line → `or motion publish is dispatchable but undocumented`) | integration |
| R16z | `crates/or_cli/tests/commands.rs::a_watcher_runs_a_sweep_and_reports_one_that_could_not_run` (a bad attach REFUSES and says `a sweep failed`, does not say `No watched render needed one`, and leaves the link stale and still watched) | integration |
| R16y | `crates/or_cli/tests/commands.rs::a_composition_sweep_needs_the_app_only_when_a_render_is_due` (a sweep of current renders answers without `--attach`; a sweep with a stale render refuses and names `--attach`; **proven red** by restoring the eager demand → `a sweep of current renders refused: … "code": "INVALID_ARGUMENTS"`) | integration |
| R16x | `apps/or_app/test/timeline_menu_rule_test.dart` (four lanes: a sequence offers title, caption, marker and every track kind; the two that cannot be scoped are root only; no handler means no item at either level; the dividers follow the items) | widget |
| R16w | `crates/or_app_bridge/src/api/timeline.rs::sequence_verb_tests::a_sequence_output_stage_can_be_stated_from_the_window` (all three land; one value at a time is the same door; asking for none is not an edit; a half-stated canvas is `INVALID_ARGUMENTS`; **proven red** by skipping the shutter write → `left: 0, right: 5000`); `apps/or_app/test/sequence_output_dialog_test.dart` (four lanes: the fields open on what the sequence is, a shutter asked for in degrees is answered in basis points, half a canvas cannot be submitted, a rate that is not `NUM/DEN` is refused in the field) | unit + widget |
| R16v | `crates/or_core/src/application/tests/sequences.rs::a_sequence_can_be_renamed_after_it_is_created` (trimmed, the id unmoved, the timeline untouched, one undo step restoring the old name); `a_rename_a_creation_would_refuse_is_refused_the_same_way` (blank and oversized answer the name code, an unheld id answers the not-found code, and nothing lands); `crates/or_app_bridge/src/api/timeline.rs::sequence_verb_tests::a_sequence_the_window_makes_can_be_renamed`; `crates/or_cli/tests/semantic_cli.rs::timeline_a_sequence_can_be_renamed_after_it_is_created`; `apps/or_app/test/sequence_rename_test.dart` (three widget lanes: the field opens with the current name selected, a blank rename cannot be confirmed, a new sequence still opens empty and says Create) | unit + integration + widget |
| R16t (spatial) | `crates/or_app_bridge/src/api/timeline.rs::sequence_edit_verb_tests::the_spatial_clip_edits_act_inside_the_shot` (slide moves the MIDDLE of three end-to-end clips, so the engine's neighbour requirement is satisfied rather than sidestepped; a set move gets its own track because a move on a packed track is refused for overlap; **proven red** by pointing the set move at an empty sequence id: `the set moved: "timeline ID must be a UUID"`) | unit |
| R16t (duplicate) | `apps/or_app/test/duplicate_sequence_clip_test.dart` (four lanes over `duplicateRouteFor`, the pure decision that replaced a fallthrough; **proven red** by routing a compound clip to the text door: `Expected: DuplicateRoute:<DuplicateRoute.sequence>`). The first version of this file read `app_shell.dart` as text and stayed GREEN under that same sabotage — it proved the branch was written, not that it was taken | unit |
| R16t (title words) | `crates/or_app_bridge/src/api/timeline.rs::sequence_edit_verb_tests::a_title_inside_a_shot_is_rewritten_without_losing_its_settings` (the words land, the clip does not move and is not retimed, because the settings come from the SEQUENCE rather than from the caller; **proven red** by routing the door at an empty sequence id: `the words changed: "timeline ID must be a UUID"`) | unit |
| R16q | `crates/or_app_bridge/src/api/timeline.rs::sequence_edit_verb_tests::a_clip_from_another_sequence_cannot_be_edited_through_this_ones_scope` — a clip id from the first shot aimed at the second shot's scope must be refused as `TIMELINE_CLIP_NOT_FOUND`, and the shot the clip belongs to must be unchanged. **Proven red** by making the sequence lookup accept the first sequence it sees: `a clip of another sequence must not be editable through this one` | unit |

## Non-goals and rejected alternatives

- Not implemented and not promised: a graph editor, effect-parameter keyframes
  (transform and opacity keyframes do ship), linked-clip semantics, speed ramps,
  multicam, adjustment layers.
- Compound clips ship at the MODEL, FORMAT, COMMAND and RENDER level as of
  R16/R16a/R16b: a sequence is created and removed by a command, listed by a query,
  a clip can name one, and the viewer draws it. What is NOT there: no sequencer UI
  (no drill-in, no thumbnail, no picker — the query and the verb exist so one can be
  built). A compound clip's sound IS mixed, by flattening the sequence into the
  timeline that draws it, so one mixer serves both levels.
- Optimistic local geometry reconciled after dispatch was rejected: a rejected
  command would leave the UI showing an edit the project never had.
- Storing whole-document snapshots per edit was rejected in favour of storing the
  media item and its insertion index.

## Open decisions

- Linked-clip semantics (one source shared by video and audio) are undecided; until
  then a split leaves independent clips.
- The page size of 100 is a measured bound, not a product decision; it may change
  with a query-cost measurement.
