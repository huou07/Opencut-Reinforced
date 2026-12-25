# Specification — Workspace and UI shell

Status: READY
Last reviewed: 2026-12-06

Scope: the shell slots and destinations, the editor layout, the Library, Settings,
guided mode, and the interaction rules that every user-visible surface must obey.
It does not govern the visual language
([design-language.md](../../../design/design-language.md)), the individual
behaviours asserted in [ux-invariants.md](../../../design/ux-invariants.md), or
the transport and editing surfaces already specced elsewhere.

Owning documents: [workspace-ui.md](../../../features/workspace-ui.md).
Implementation: `apps/or_app/lib/` (shell, panels, inspector, timeline widgets,
palette, menus), `apps/or_app/lib/library/` (templates, text presets, sound
library, usage guide), `apps/or_app/test/`.

## Purpose

Every capability must be reachable, visible and honest about availability; the
shell must keep presentation state only, so no second editable project model can
grow in Dart.

## User-visible behaviour

- Four project-independent destinations (Home, Projects, Library, Settings) live
  in one rail; the editor replaces the workspace once a project opens.
- First run explains the app in three sentences with three actions, states the
  measured host facts, and never opens a modal tour. `Show the Introduction`
  restores it.
- The Library is a real catalogue with four tabs (Templates, Text, Sound, Guide).
- The editor has one bar per zone, a tabbed library, a centre viewer, a right rail
  with the Assistant and an optional advanced Inspector, and one timeline control
  row.
- Guided mode changes what is shown, never what is possible.

## Requirements

- **R1** Flutter holds presentation state only: navigation, panel layout,
  selection, input and bounded read-model caches. A second editable project model
  in Dart is a defect.
- **R2** Every visible action either works or is visibly unavailable with its
  reason; a silent no-op or a dead entry is a defect.
- **R3** A permanent new shell region needs justification; new features reuse an
  existing slot or a dialog/sheet.
- **R4** The first-run panel is shown until the person starts a project or
  dismisses it, its dismissal is stored beside the other preferences, an
  unreadable preference file shows it again, and the palette can restore it.
- **R5** Host facts (platform, build, processors, memory, free space on the export
  volume, export formats the linked encoder opens) are measured, and a line is
  absent until it has been measured — never guessed.
- **R6** A template never bundles media and never asks for a frame rate it already
  supplies; text overlays become ordinary text clips.
- **R7** Library sound presets are real 16-bit PCM WAV files imported through the
  ordinary media command; the Library is not a second media path.
- **R8** The shortcut sheet is generated from the same map the shell dispatches,
  and a bound key without a printed row fails the test suite.
- **R9** Keyboard and pointer reach the same actions; every gesture dispatches one
  command; simple and advanced are visibility preferences over one state and one
  command set.
- **R10** Shortcuts never fire while a text field holds focus.
- **R10b** A workspace fact the top bar states MUST stay stated at every
  supported desktop width. The save word and the transient status line are the
  two the bar is for, and both are gated on width: below 1100 px the words do not
  fit. What may collapse is the *words*, never the state — the dot carries
  `Saved`/`Unsaved` as a semantics label when the word is hidden, and the
  transient line (export progress, its completion, an import count, a failure)
  keeps its text at every desktop width because it is the only visible statement
  of what the app is doing. Only a phone-width bar may fold that line into a
  tooltip. Measured 2026-11-14 at 1024 px: a finished export was a grey icon.
  This is the responsive form of "status not communicated by colour alone".
- **R10c** The layout MUST survive a system text-size preference of at least
  200 %. Where a fixed geometry cannot grow — the timeline lane is drawn against
  one height, so the ruler, the clip bodies and the drag maths all agree on it —
  the text is clamped to what that geometry can state rather than allowed to
  paint over the neighbouring clip, and the clamp is derived from the geometry
  instead of chosen by hand. Only the surface with a fixed geometry is clamped;
  everything else honours the preference in full. Measured 2026-11-14 at 200 %:
  a track header overflowed its 58 px lane by 7 px on every frame, while the
  same journey at 130 % was clean.
- **R10a** The shell never leaves the keyboard ownerless. When nothing holds
  focus — after a dialog pops, a field is disposed mid-edit, or a route hands
  control back without restoring focus — the shell reclaims it, because a key
  delivered with the primary focus on the enclosing modal scope reaches no
  handler: the shell's shortcut map is a descendant of that scope and dispatch
  walks upward from the focused node. The key is not swallowed by another
  handler and produces no error; it simply does nothing, which is why this is
  invisible until a journey that depends on it fails. Reclaiming is a no-op
  while a field or any other real node holds focus, so R10 still holds.
- **R11** The compact layout exposes the same semantics as the desktop rail, with
  selection carried by fill and border rather than colour alone; the editor stacks
  below 980 px and reaches every tool through the dock sheet.
- **R12** The menu bar renders from one description: the native macOS bar and the
  in-window bar on Windows and Linux disable the same entries under the same
  conditions.
- **R13** Guided mode is a stored preference (a version-1 settings file opens in
  guided mode) and only changes presentation: the next-step hint, export by
  intent over the same three profiles, and composition guides painted in Flutter
  after presentation and never written into an exported frame.
- **R14** Settings owns resources and updates: the runtime check, the speech-model
  manager, the release check (download to Downloads and open — never silently
  replace the app), the measured This machine and Export formats panels, the
  companion-tool list, and the performance plan that names the chosen encoder and
  any fallback.
- **R15** Optional components follow install/repair/remove, where remove deletes
  only files recorded in `<runtime>/.or-speech-install.json`; a hand-copied runtime
  refuses removal.
- **R16** Status and error feedback go through the shared snackbar, not per-screen
  widgets.
- **R17** An unreadable or missing asset never leaves a blank surface: the Library
  and the guide state what is missing and offer the fix.
- **R18** Open projects MUST be groupable in the tab strip, and a group MUST be a
  LABEL on a tab rather than a container of tabs. Collapsing a group MUST change only
  what is drawn — no tab closes, and its heading MUST remain drawn, or the only control
  that can expand the group again disappears with it. Deleting a group MUST leave every
  tab in it OPEN and ungrouped: tidying the strip is not quitting a project. A tab MUST
  record the group's ID rather than its name, so renaming a group cannot strand its
  tabs, and a stored session in which a tab names a group that is not there MUST be
  refused rather than silently repaired. Every group control MUST be absent rather than
  inert when the shell cannot apply it, and the same operations MUST be reachable from
  the CLI, because a capability only the GUI has is one an agent cannot use. Every
  gesture that changes the row MUST write it: a drag, a collapse, a group delete, a
  group assign and making a group are the same kind of edit as opening or closing a
  tab, and a row that survives some edits and not others is worse than one that never
  claimed to — it teaches a person the arrangement is saved and then forgets it. A
  remembered tab MUST carry the playhead the person left it at, and the value MUST
  be read from the session at SAVE time rather than accumulated by a stream: a map
  that some event fills is a map that is filled when that event happens and empty
  when it does not, which is how a remembered tab came back at the start of its
  project while the field that held the position existed and the restore read it.
  The same rule MUST hold for the TIMELINE VIEW: a remembered tab MUST carry the zoom
  and the horizontal scroll it was left at, read from the panel that is showing it,
  and a restore MUST apply both. The panel MUST report a change rather than be polled,
  because only the panel knows when a value MOVED and the row is written on a gesture
  the shell never sees; the report MUST be de-duplicated so a scroll notification that
  changed nothing does not rewrite the file, and the save it triggers MUST be
  debounced, because a drag notifies on every frame. A restore MUST wait for the
  scroller to exist instead of applying a one-shot callback: the restore runs while
  the project is still opening, so the first frame has no scroll position and a
  single post-frame jump silently drops the offset while keeping the zoom — a
  half-restore is worse than none, because it looks like the feature works.
- **R19** Export state MUST belong to the project that owns it, not to the window.
  With several projects open, a project exporting in the background MUST NOT
  disable export for the project in front, and the cancel control MUST cancel the
  job of the project the person is looking at — never another project's. A
  background project's export MUST be visible on its tab, because the strip is the
  only place a project that is not in front can say anything at all. Closing a
  background tab whose export is still writing MUST be refused, for the same
  reason the editor refuses to close the project in front: the same action must
  not lose different amounts of work depending on which tab it is aimed at. A
  background project's summary arriving mid-flight MUST NOT replace the editor's
  view of the project in front.
- **R20** The workspace MUST be able to list the work it is running, naming the
  PROJECT each job belongs to, because a background project's job is otherwise
  visible only as a spinner on its tab. A job row MUST be identified by the tab it
  belongs to rather than by the project's displayed name: two projects may share a
  name, and a cancel resolved by name stops the wrong job. A progress bar MUST be
  drawn only when the engine reported a measurement — a bar pinned at zero claims
  a measurement nobody made — and a cancel control MUST be absent on work that has
  already stopped.
- **R21** The library MUST list the bundled asset catalogue from the CATALOGUE, not
  from a second hand-written list in the app: two lists describing one catalogue
  can disagree, and nothing would notice. A search and a kind filter MUST narrow
  what the catalogue returns rather than decorate it, an unknown kind MUST narrow
  nothing rather than everything (a stale spelling must not empty the library), a
  licence MUST be stated in terms a shipping decision can use — answered from the
  decomposed fields, because a licence label cannot be acted on — and a FAILED read
  MUST be reported as a failure rather than drawn as an empty catalogue, since
  "ships nothing" and "could not be read" are different claims.
- **R24** An asset entry that names a file MUST name a file OR can produce: one
  renderer produces the bytes, the catalogue records their digest and size, and a
  caller writes a file only when the renderer's own digest matches the recorded
  one. A second synthesiser in a second language is a second answer to "what does
  this sound like" — the CLI could not produce the sound the button inserted, and
  the catalogue could not record a hash for either — so the bytes have exactly one
  producer. A row MUST show the size and the digest it is vouching for, so a file
  and a recipe are told apart on the row rather than by pressing a button, and a
  refusal MUST say which of the four things went wrong rather than writing an
  unverifiable file into a project.
- **R25** A person MUST be able to add a file of their own to a library the app
  lists, and the library MUST own what it describes: the bytes are COPIED beside the
  entry's record, never referenced, because an entry that stored a path into somebody's
  Downloads folder goes quiet the first time they tidy up and a library that loses
  entries without saying so is worse than no library. Each entry MUST record the
  licence as the four facts a shipping decision reads — whether a credit is required,
  whether a paid video may use it, whether a derivative may be shared and whether that
  derivative must carry the same licence — rather than as one label, because
  `CC BY-NC 4.0` cannot be acted on by a program. Each entry MUST record the digest of
  the bytes it copied and a listing MUST report the state of every entry: intact,
  missing, changed or unreadable. The state MUST be read out loud on every entry and
  not only on the broken ones, because a list that speaks only when something is wrong
  makes silence ambiguous between "all good" and "nothing was checked". A changed file
  MUST NOT keep being described as intact: the licence line describes the file that was
  added, and editing a copy in place produces a different file. A refused add MUST say
  which rule it broke — an unknown KIND is refused as a kind, naming the kinds that
  exist, rather than as a file name, because those are different mistakes and the second
  answer sends a person to look at the wrong thing. The name an entry defaults to MUST be
  the last segment of the path it was added from, with its extension removed, and MUST be
  read the same way whatever separator the path uses: a path this build is handed did not
  necessarily come from this platform, and splitting on the running platform's own
  separator alone leaves the whole path in the name. Nothing in the library MUST be
  downloaded on the app's own initiative: fetching content by itself is a licensing
  decision made on the person's behalf, and adding a file they already have answers the
  same need without making it.
- **R23** A group MUST be addressable by every identifier this program prints
  for it: its display name, its folder (relative to the workspace root), the
  folder's last segment, and its id. A verb MUST NOT print an identifier that a
  later verb refuses — the workspace's own output is the documentation a person
  follows. Resolution MUST live in ONE place shared by `workspace add` and
  `workspace fork`, so the two cannot disagree about which spellings work, and a
  refusal MUST list the groups that exist rather than only the one that does not.

**R22** The runtime's memory ceilings MUST belong to the MACHINE, not to a
  project: every `PreviewRuntime` in one process MUST charge one shared set of
  counters, because the GPU device is already process-global and three open
  projects each claiming a full allowance is a bound on nothing. A budget MUST be
  a ceiling on bytes HELD rather than a reservation, so one project may use the
  whole allowance when nothing else runs — a fair-share quota would refuse work to
  the only project open. Isolation MUST remain available to a caller that asks for
  its own counters (`RuntimeBudgets::new`), and a bounded one-shot probe MAY keep
  private counters so an import cannot crowd out a playing preview.

## Data model and invariants

- Preference stores: `welcome.json` (first-run dismissal), `editor-settings.json`
  (guided mode, guides, inspector visibility, performance mode and overrides),
  `narration-settings.json`, and the assistant settings store. Each is versioned
  and tolerant of an older version.
- One window owns ONE store per file, and that store — not the screen — is the
  authority on the value: a surface changes a preference through
  `EditorSettingsStore.update` with a function, so the change is applied to the
  freshest value rather than to a copy the screen read earlier. A surface that
  keeps its own copy and writes it back replaces whatever another surface stored
  in between.
- Read models are bounded caches; they are refreshed from project reads and never
  become a source of truth.
- The guide's shortcut rows are derived from the platform seam (`Cmd` on macOS,
  `Ctrl` elsewhere), not hard-coded per screen.

## Component responsibilities and contracts

- The shell owns slots, destinations, the palette, the menu description and the
  single `Shortcuts`/`Actions` map.
- Panels own a bounded read view of one concern and dispatch commands.
- `apps/or_app/lib/library/` owns catalogue data (templates, text presets, sound
  synthesis, usage guide) and never project state.

## Errors, cancellation and recovery

- A failed measurement is reported as unmeasured, not as zero.
- A failed export or import leaves the surface usable and states the reason.
- A dialog that cannot complete (for example recording) will not close silently;
  it says why, and teardown stops the capture.
- An action that needs a project is unavailable with the reason before it is
  attempted.

## Performance and resources

- First-frame host facts are measured once and reused for Settings and the export
  dialog; the UI must not block the first frame to collect them.
- The panel refresh budget is the preview tick; a panel that rebuilds on every
  frame is a defect.
- Bounded read-model pages (100 items) keep a large project from being materialised
  into Python-free but still expensive widget trees.

## Cross-platform behaviour

- macOS, Windows and Linux share one Dart implementation; only the platform seam
  (shortcut labels, menu bar rendering, file dialogs) branches.
- The compact layout applies to narrow windows on every desktop, not to a named
  platform.
- Android is not a release target; the shell code that exists there is not claimed
  as verified.

## Acceptance criteria

- **AC1** Every shell entry opens a real surface; no entry is a placeholder.
- **AC2** An action needing a project is unavailable with its reason, never a
  silent no-op.
- **AC3** The shortcut sheet lists every bound key, and `shortcut_sheet_test.dart`
  fails when a binding lacks a row.
- **AC4** A shortcut does not fire while a text field has focus.
- **AC5** The compact layout keeps every tool reachable through the dock sheet,
  and a tool the dock offers opens the SAME panel the desktop rail opens. A
  sheet that answers a tool with "Unavailable in this Developer Preview" is a
  dead control: `Levels` and `Scopes` did exactly that at 320x440 while the
  rail beside the viewer drew `CompositionPanel` + `MeterPanel` and
  `ScopesPanel`.
  A tool's DESCRIPTION is part of that rule too: the dock's own tooltip is a claim
  about the sheet, and it outlived the sheet's branch list twice — it said
  `Scopes`, `Levels`, `Text`, `Audio` and `Motion` were "unavailable in this
  Developer Preview" while the sheet drew all five. Both come from one list
  (`_toolSheetTools`, `_toolDockDescription`).
  The same rule binds the panel the two layouts SHARE: the compact mount of
  `EditorTimelinePanel` omitted `bladeMode`, `onToggleBladeMode`,
  `onInsertSequenceClip` and `onRequestMarker`, so the blade button drew
  disabled and the + menu had no "Add sequence clip…" or "Add marker at
  playhead" row. A parameter the desktop mount answers and the compact one
  does not is a control the compact layout cannot use.
  Three panels proved it: `EditorTimelinePanel` lost four arguments (blade,
  sequence clip, marker), `EditorViewerPanel` lost three
  (`selectedVisualSettings`, `onCommitTransform`, `hasTimelineContent`, so
  there was no transform box and the placeholder claimed an empty timeline)
  and `EditorInspectorPanel` lost five (`onSetReversed`, `onSetFrozen`,
  `onSetSequenceFrameRate`, `onSetSequenceShutter`,
  `sequenceShutterBasisPoints`, so Reverse, Hold-this-frame and both
  sequence setters were absent). A scan that compares every argument list
  per widget finds them; nothing else in `apps/or_app/lib` differs.
- **AC6** The menu bar disables the same entries on every platform under the same
  conditions.
- **AC7** A template creates a project without media and without asking for a
  frame rate, and its overlays are ordinary text clips.
- **AC8** A Library sound preset imports as real media through the media command,
  and its bytes are the ones the catalogue records: the Sound tab, the bundled
  asset catalogue and `or assets render` take their bytes from ONE renderer
  (`or_audio::sfx`), and the app writes a file only when the renderer's own digest
  matches the catalogue's. An entry whose id this build does not render, whose
  bytes are empty or answered for another entry, and whose digest does not match,
  are four different refusals in words, never a silently written file.
- **AC9** Guided mode toggles only presentation, and composition guides never
  appear in an exported file.
- **AC10** Removing an optional component deletes only its recorded files, and a
  hand-copied runtime is refused.
- **AC11** A preference a surface does not show survives a change made by a
  surface that does not show it: toggling a guide leaves the pinned H.264
  encoder, the chosen graphics backend and the recorded hardware fingerprint
  untouched, in memory and in `editor-settings.json`. A class that declares a
  field its own `copyWith` does not state fails a source-scanning lane over
  `apps/or_app/lib`.
- **AC12** A preference file that more than one surface writes carries each
  change as a change, not as a copy: the Settings screen saving the Azure region
  leaves the voice the voiceover dialog pinned in the same session, in memory
  and in `narration-settings.json`. `NarrationSettingsStore` is the authority
  (`load`, `update`, `lastKnown`), and the cloud-voice panel reports the one
  field it owns rather than a whole settings value.
- **AC13** The same holds for the assistant preferences, which two surfaces
  write: the assistant's own settings dialog and the Settings screen's runtime
  panel, which pins a harness path. A dialog that changes the workspace mode
  leaves the pinned harness path, the model and the reasoning effort as the file
  holds them, in memory and in `assistant/settings.v1.json`.
- **AC14** `editor-settings.json` has three writers in one window — the editor
  shell, the Settings screen and the Performance panel — and each one names a
  change rather than a whole value: choosing a graphics backend in the panel
  leaves the H.264 encoder pinned elsewhere, and a guide switch leaves both, in
  memory and in the file. The panel's callback therefore takes an
  `EditorSettingsChange` (`EditorSettings Function(EditorSettings current)`),
  not an `EditorSettings`, because a panel that sends the value it was drawn
  from can only send a copy older than the file.
- **AC15** An asset-catalogue row states the FILE it describes — its size and the
  head of its digest — so "a sound with bytes" and "a recipe the editor applies"
  are told apart on the row rather than by pressing a button to find out. Only a
  row with a file offers an add action, and an add reaches a real project: the
  bytes are written, imported through the media command like any other audio, and
  the clip survives save and reopen with the length the catalogue states. A failed
  add is reported in the panel, not swallowed.

- **AC16** A project records WHICH catalogue asset each imported file is, so the
  credit a licence owes is answerable from the project rather than from a list a
  person retypes. The project stores the **id**, never the licence text: the build
  resolves the words on every read, so a licence corrected in a later build reaches
  every project that already used the asset. An id this build cannot resolve is
  refused by name at import (`INVALID_ASSET`, distinguishing a malformed id, an id
  no entry carries, and a recipe with no file) and a document naming one refuses to
  open, because a project whose credits cannot be computed is worse than a project
  that says so. The media row states the credit where the file is listed, so the
  person assembling the video is the one who can see what to print. A relink that
  does not restate the id keeps the recorded credit, because moving a file is not
  a claim that it stopped being the same asset; a stated id wins, and a refused id
  changes nothing.
- **AC17** A catalogue answer that no longer carries the row a person acted on
  MUST be reported, not silently replaced. After a download the selected row is
  the model that was downloaded; after a removal it is not an unrelated model
  without a sentence. The rule that resolves an id is therefore allowed to answer
  **null** — unlike the initial pick, which falls back to the first row because a
  dialog has to select something — and the dialog's error line names the row that
  vanished and the row that took its place.
- **AC18** The credits a finished video owes MUST be readable from the project
  itself, in the words the licences state, before the file is exported. A project
  that uses a catalogue asset whose licence requires attribution MUST NOT be able
  to reach a delivery step without the line being shown to the person choosing
  where to publish. The list MUST be read from the SESSION rather than the last
  saved file, so an asset imported a minute ago counts; it MUST be deduplicated,
  so the same sound used twice is one credit; and it MUST be resolved by this
  build's catalogue, so a licence corrected later reaches every project that
  already used the asset. A project of ordinary files owes nothing and MUST draw
  no row at all, because a heading over nothing is a question with no answer.

- **AC19** A delivery a project made in an EARLIER launch MUST still be offered
  for reuse. The remembered thing is the folder and nothing else: the plan beside
  the delivery says which frames still match, and the host refuses with a reason
  whenever it cannot trust that plan, so a stale, moved or hand-edited record
  costs a full render and never a wrong file. The memory MUST be written through
  a CHANGE applied to what is on disk rather than a whole value read earlier,
  because two exports in flight would otherwise drop each other's folders, and a
  failure to write it MUST NOT turn a delivered file into a reported failure.
  Only a profile whose frames are independent files may reuse a delivery. A
  remembered address whose folder or plan sidecar is gone MUST NOT be promised in
  the dialog, because the dialog speaks before the host is asked and a promise
  that turns into a full render costs the person the wait it said it would save;
  whether the FRAMES still match is still the plan's answer, not the shell's, and
  a permission failure on the cheap check MUST leave the dialog silent rather than
  refuse the export. A finished export MUST be recorded as the project's delivery
  ONLY when its profile is one whose frames are independent files: recording an
  encoded file's path replaces the sequence folder a later export would copy
  frames from, and the two are different facts about the same project.

- **AC20** A delivery's receipt MUST be readable from the window that promised it,
  and its answer MUST distinguish three situations that a difference list cannot:
  no differences because nothing moved, differences naming each clip that did, and
  a receipt written for ANOTHER project, which MUST be reported as unrelated rather
  than as agreement — `RenderSnapshot::differences` answers an empty list when the
  two snapshots name different projects, so a boolean over that list says two
  unrelated files agree. A receipt opened when no project is open MUST report the
  file's own facts and MUST NOT claim a comparison nobody made. The comparison MUST
  read the SESSION rather than the last save, because an edit a minute ago would
  otherwise compare as unchanged, and the sidecar's name MUST come from ONE rule
  shared by the export that writes it and the window that reads it. The offer to
  open one MUST follow the project's last delivery of ANY profile, not only the
  reusable sequence folder: every profile writes a receipt, and an encoded delivery
  has a receipt with no frames to copy. The two must be recorded as different
  facts, because a video named as a reusable folder is the defect that loses frames.

- **AC21** A file a person adds to their own library MUST come back with its bytes, its
  licence facts, its credit line and a digest that still matches, and the listing MUST
  say on every row whether the stored copy is intact. A copy edited in place MUST be
  reported as changed rather than intact. Removing an entry MUST remove the bytes it
  owns and MUST say when there was nothing to remove; adding a file under a name that
  already exists MUST replace that entry and MUST remove the file the old entry owned,
  because one entry must not leave two files behind. A file with no usable extension
  and an empty file MUST be refused rather than listed, and a library at its cap MUST
  refuse a new entry while still accepting a replacement of one it already holds. A
  library that cannot be read MUST be reported as unreadable rather than drawn empty,
  and a build without the library MUST draw no section at all rather than an empty one:
  "you added nothing" and "this build cannot see what you added" are different
  statements.

- **AC22** A path handed to the library MUST yield the same entry name whichever separator
  it uses: a POSIX path, a path with backslashes and a Windows-looking path with forward
  slashes MUST all name the file `knock` when the file is `knock.wav`. Reducing the split
  to the running platform's own separator MUST fail the check, because the failure it
  causes — an entry named after the whole path — is invisible on a host whose separator
  that path happens to use.

- **AC23** An icon-only control MUST carry a name: an `IconButton` with neither a
  `tooltip:` in its own argument list nor a `Tooltip(message: …)` wrapper has an
  empty accessibility label and an empty tooltip, so a screen reader announces a
  button and nothing else. Measured on two probes mounted side by side: the named
  one reported `tooltip=[Clear the search]` and the bare one `tooltip=[]`, both
  with `label=[]` — which is why the tooltip is the property the check reads, and
  why reading `label` alone would pass for ever. The check MUST brace-match each
  constructor's own arguments and the `child:` chain above it rather than reading a
  window of lines: the first version looked sixteen lines either side and PASSED
  against its own mutant, because a neighbouring control's tooltip was inside the
  window.

- **AC23a** The same rule covers the icon-only tap targets that are not
  `IconButton`s. An `InkWell` or `InkResponse` whose whole child is a glyph, with an
  `onTap:` and no name, has an empty label and an empty tooltip for the same reason —
  measured on a bare `InkResponse(child: Icon(Icons.star))` (`label=[] tooltip=[]`)
  against the same control under `Semantics(label: 'Star this look')`
  (`label=[Star this look]`). The sweep found six: the motion library's message
  dismiss cross, its per-asset select checkbox, the scene editor's layer-outline
  swatch and its layer checkbox, the saved-transition eye in the inspector, and the
  transition preview's replay button. A drag handle is deliberately out of scope:
  the two viewer overlays draw `GestureDetector`s whose `onPanStart`/`onUpdate`/
  `onEnd` are the whole control and which have no `onTap`, so there is nothing a
  screen reader could operate.

- **AC24** The command palette MUST run the highlighted command on Enter and move
  the highlight with the arrow keys. Before this, typing a command and pressing
  Enter did nothing at all (the field had no `onSubmitted` and the rows are
  reachable only by Tab), and nothing on screen said which row Enter would run —
  measured: `afterDownEnter open=1 ran=[]`. The highlight MUST follow the LIST:
  narrowing the query resets it to the first match, so a stale index cannot point
  at a command the person is no longer looking at. Enter on an empty result list
  MUST run nothing and leave the palette open.

- **AC25** A dialog that autofocuses a single-line text field MUST run its primary
  action when Enter is pressed, and the field's `onSubmitted` MUST call the SAME
  function the button calls rather than a second copy of it. Two dialogs broke
  this — the marker "Add"/"Rename" dialogs in
  `apps/or_app/lib/screens/editor_timeline_panel.dart` and
  `apps/or_app/lib/screens/editor_timeline_actions.dart`, whose fields had no
  `onSubmitted` at all, and the motion library's "Save scene to library" dialog —
  and a sweep of every `TextField` in `apps/or_app/lib` with `autofocus: true`, a
  single line and no `onSubmitted` leaves exactly one file:
  `apps/or_app/lib/shell/command_palette.dart`, where Enter is deliberately read by
  the ancestor `Focus` (AC24) because that list is the thing being driven, not a
  form. A probe also found that the motion dialog disposed its
  `TextEditingController` while the route was still animating out, so EVERY save
  printed `A TextEditingController was used after being disposed` — invisible
  because no lane had ever opened that dialog.

- **AC26** A control that removes something MUST say so when the removal did not
  happen. The effect browser's SAVED LOOKS bin awaited a `Future<bool>` and read it
  nowhere, so the only sentence came from the `catch`; `PresetError::Storage` arrives
  as `false` — the same answer as "there was no such look" — so a refused removal
  kept the chip and drew nothing, which reads as a dead button. The answer alone
  cannot be reported (a look already gone is also `false`), so the reload decides:
  a look still in the list was not removed and the row says
  `That look could not be removed from the store.`; a look that is gone says
  nothing.


- **AC27** A failed preview tile MUST say which reason it failed for, when the
  reason is on the preview. `ProjectMediaPreview.errorCode` carries four
  (`ARTIFACT_NOT_FOUND`, `ARTIFACT_READ_FAILED`, `INVALID_ARTIFACT_RESPONSE`,
  `PREVIEW_UNAVAILABLE`) and the 52×36 tile in
  `apps/or_app/lib/screens/editor_media_preview.dart` read none of them: all four
  drew `Preview unavailable. Retry.`, which is one sentence for four facts, and
  the tile is the whole retry target so the sentence is the only thing a person
  has to go on. The words live in `mediaPreviewFailureLabel`
  (`apps/or_app/lib/production/media_preview_kinds.dart`), next to the rule that
  picks the artifact kind, and the tile draws it as both the tooltip and the
  semantics label. A code this build has not learned keeps the general sentence:
  something is missing and asking again is all that is on offer.

- **AC28** The inspector MUST re-read a clip's settings when the resolved CLIP
  arrives, not only when a revision changes. The shell resolves the selected clip
  out of the clip page whose `project_revision` matches the project's own
  (`_selectedInspectorClip` in
  `apps/or_app/lib/screens/editor_shell_preview_screen.dart`), and a
  `project_changed` event lands the new revision before the page catches up — so
  a reload can run with no clip at all, refresh the visual fields, and skip the
  audio read, whose rows are offered only for a resolved media clip. When the
  page caught up, the rows were drawn again from text controllers nothing had
  re-read. Measured on `scripts/ui_scenarios/video-clip-audio.json`: after an
  undo the `Reduce noise (dB)` field held the pre-undo 12 while the project said
  0 (`step 33 (expect_value) wrong_value … expected "0" but the field holds
  "12"`, twice in five runs). `didUpdateWidget` in
  `apps/or_app/lib/screens/editor_inspector_panel.dart` now also reloads on a
  change of the resolved clip's id or content kind.

- **AC29** A bridge refusal MUST reach a surface as the window's own exception, and
  the guard that proves it MUST read the Rust sources without cutting them short.
  `rust.ProjectBridgeError` is generated, implements `FrbException`, and has no
  `toString`, so an unconverted one reaches a person as
  `Instance of 'ProjectBridgeError'` with both the code and the reason gone. The
  reader in `apps/or_app/test/bridge_error_guard_test.dart` used to cut every Rust
  file at its first `#[cfg(test)]`; `crates/or_app_bridge/src/api/project.rs`
  mentions that attribute at line 3 577 inside a doc comment, so eleven thousand
  lines were invisible and eleven gateway methods — every composition-ledger
  method, `listProjectSequences`, `sequenceTimeline`, `listShaders`, and the three
  identity reads that submit a render job — let the error through.

- **AC30** A refused motion render MUST read as a sentence on every surface that
  shows one. `crates/or_app_bridge/src/api/motion.rs` answers four rasteriser,
  parser and encoder refusals as `failure(error.code(), error.code().to_owned(),
  …)`, so `view.message` IS the wire code for them. The materialise dialog has
  read `projectErrorMessage` since §4 of the evidence page; the library panel's
  `_insert`/`_renderAgain` and the drag-to-timeline path in
  `apps/or_app/lib/screens/editor_shell_preview_screen.dart` printed the message.
  All three now go through `motionRenderFailure`
  (`apps/or_app/lib/motion/motion_render_failure.dart`), which asks the table when
  a code arrived, keeps the words when the table does not know them, and falls
  back only when no view came back at all.

- **AC31** A refusal MUST reach the surface that is in front of the person, and it
  MUST be the refusal that actually happened. `timeline.sequences.create` refuses
  three ways with three codes and three sentences; the picker that offers to make a
  shot answered every one with a single guess naming two of them, and the shared
  runner reported the failed command as a snackbar behind the open dialog.
  `onCreateProjectSequence` answers `(List<ProjectSequenceSummary>?, String?)` — the
  list it made, or the engine's sentence — and passes `onFailure:` so the runner
  does not report the same failure twice.

- **AC32** A press the shell refuses because another action owns the project MUST say
  so, and MUST say it the same way. Nineteen entry points consult `_busy`; three
  returned in silence — `_createProject`, `_openProjectLocation` and `_closeProject` —
  and ten more did too because their controls are drawn by callers that never pass
  `_busy` (the media library's remove, relink, relink-missing and reduce-noise, the
  caption import and export, generate captions, manage speech model, clip volume, the
  insert dialog's add-a-track, and the motion dialog's add-to-timeline). All nineteen
  call one helper, `_refuseWhileRunning()`, holding one `busySentence`; the importer's
  drifted "…then import again." spelling is gone. No dialog and no picker may open
  behind the running action.

- **AC33** A refusal the viewer shows MUST read as a sentence when the app table holds
  one. `_errorMessage` in `apps/or_app/lib/screens/editor_viewer_panel.dart` returned
  `ProjectGatewayException.message`, so `INVALID_SEQUENCE_CANVAS` — raised by
  `set_timeline_sequence_canvas` with "choose an even canvas size between 16 and 7680
  within a 4:1 ratio" — and `INVALID_SEQUENCE_FRAME_RATE` both printed the engine's
  fragment in the `preview-error` banner. It answers `failureSentence`, and a failure
  the table does not know keeps its own words.

- **AC35** A compact window MUST reach the same doors on an open sequence's contents as the
  desktop rail. `SequenceContentsPanel` draws each control only when its callback arrived —
  `sequence-contents-remove` under `if (onRemove != null)`, and the title and caption offers
  vanish with theirs — so a mount that forgets a callback does not draw a disabled button, it
  draws nothing at all. The compact Inspector sheet's drill-in
  (`apps/or_app/lib/screens/editor_shell_preview_screen.dart`, the `SequenceContentsPanel` built
  inside `_showMobileToolSheet`) passed `onRemove`, `onAskTitle` and `onAskCaption` to nobody
  while the rail's copy passed all three, and at a phone-sized window that sheet is the ONLY
  route to a drill-in: the clip menu's `secondary_tap` lands under the tool dock. A shot opened
  on a phone could therefore not be removed, titled or captioned. Both mounts now hand over the
  same three doors, and the caption door stays gated on the sequence holding a CAPTION track
  (a caption on a text track is a refusal the engine writes, not an offer the panel makes).

- **AC37** A media insert MUST behave the same on both mounts of the tool panel. Adding a
  clip needs a track, and `showInsertTimelineDialog`
  (`apps/or_app/lib/screens/editor_timeline_panel.dart`) creates the one its insert needs
  through `onEnsureTrack` rather than answering "Add a compatible Video or Audio track
  first." — because a person who dropped a file on an empty timeline said what they wanted,
  and a track is what it takes. The rail's mount of `_EditorToolPanel` passed
  `onEnsureTrack` and the compact sheet's mount did not, so the SAME file, on the SAME
  build, opened the insert dialog on a wide window and printed the chore on a phone. Both
  mounts now pass it, gated on the same fact (`isProjectWorkspace && !busy`), and a track
  somebody deliberately LOCKED still answers the sentence rather than being created around:
  the lock is a statement about that timeline, not a gap to fill. Proven by
  `apps/or_app/test/widget_test.dart::the compact media insert creates the track it needs
  too` and by `scripts/ui_scenarios/compact-auto-track.json` at 800x900.

- **AC38** No two mounts of the same widget MAY omit different callbacks. The panels in
  this app draw a control exactly when its callback arrived, so an omitted argument draws
  nothing rather than a disabled button — and three defects in one session (§69, §70, §71)
  were exactly that, each found by diffing the mounts by hand. `apps/or_app/test/
  mount_drift_test.dart` performs the diff on every commit: it reads every widget class's
  `this.on…` constructor parameters, every construction site's depth-0 `on…` arguments, and
  fails when two sites omit different names. Differences that are the POINT are recorded
  with the exact set they omit — the sheet that can be dismissed beside the rail that
  cannot, the three gestures of one pointer surface, the drag target with no click action,
  the screen mounted with no project open — and a record that stops describing a real
  difference fails too.
  * A record keyed on the class alone would be a permanent exemption; keyed on the exact
    omitted set it is a statement, and a callback newly dropped on that same class changes
    the set and fails.
  * It cannot see a callback that reached a mount and was dropped one level lower, and it
    says nothing about whether an argument's VALUE is right. Both are stated in the lane's
    own doc comment rather than left for a reader to assume.

- **AC39** A licence the app shows MUST be the licence the catalogue records, and no screen
  MAY state a licence of its own for content the catalogue describes. The Library's
  **Bundled content and licences** panel stated `Generated on this device` and "No
  attribution is required because no third party owns the samples" about all seven bundled
  sound effects, which `or_core::asset_catalog` records as MIT with an obligatory credit
  line — the same line the media row, the export dialog and `or assets credits --project`
  print. It is built from the catalogue now: one row per kind, its licence, its attribution
  and its paid-video answer derived from the entries rather than written beside them, and
  one list of kinds (`apps/or_app/lib/library/asset_kinds.dart`) shared with the assets tab
  so the two cannot label the same wire kind differently.
  * A row MUST say `paid videos not allowed` when any entry of that kind says so: a licence
    screen that averages an answer is worse than one that omits it.
  * A build with no catalogue, and a read that failed, MUST be told apart — "this build
    ships nothing" and "the bridge is down" are different statements, and neither may be
    drawn as an empty catalogue.
  * Content the catalogue does not describe (the bundled fonts, the per-project music
    generator, the motion library) MAY be stated by hand, and MUST say where it came from.

- **AC40** A panel header MUST keep every word of a trailing badge at any window width.
  `OrPanel` and `OrSectionHeader` are the two widgets every panel in the app is built
  from, and both put the badge on the title's row. A badge is a sentence about the whole
  panel (`Large centred headline for an opening frame.`), not a word, so at a phone-sized
  window the row cannot hold both: measured on the Library's Text tab in the running app at
  320x440, `A RenderFlex overflowed by 22 pixels on the right` and, on the next preset
  card, `20 pixels` — a render exception a person sees as the yellow-and-black striped
  bar, once per card, with the sentence clipped behind the panel's own border. Below the
  shell breakpoint (`OrBreakpoints.isCompact`, 760 px, measured against the header's own
  available width rather than the window's) the badge takes its own line under the title;
  above it the layout is unchanged, and a panel with no badge is unchanged at every width.
  * A badge MUST NOT be dropped, ellipsised or clipped to fit: a licence or a state the
    panel states about itself is the reason the badge exists. The rule holds at 200 %
    display scale, where the badge is measured once more and still fits its own line.

- **AC41** The app's gateway contract MUST NOT declare a door nothing reaches. Every
  method on `ProjectGateway` is a statement that the window can do something; one that no
  production code, no lane and no scenario names is a promise the product does not keep,
  and it hides the different question — whether a verb the engine publishes has no way
  into the window at all — behind a method that looks like the way in. Measured on
  2026-12-06: 138 declarations, three unreached (`importTimelineCaptions`,
  `refreshComposition`, `runSequenceCommand`), each superseded by a live sibling.
  * Removing a door MUST remove everything that existed only for it: its implementation,
    its doubles, and any shape only it returned.
  * A door the app cannot reach but the CLI drives stays on the BRIDGE — the two are
    different contracts, and this rule is about the window's.
  * The lane counts a mention anywhere outside the two files that spell the contract,
    including one in a test double. Whether a person can actually reach a door is the
    capability matrix's question, not this one.
  * A lane that walks the filesystem MUST read a path the same way on every host. This
    one excluded itself from its own search by suffix, which is `test/…` on Linux and
    macOS and `test\…` on Windows: green on two hosts, red on the third, for the whole
    increment. Paths a lane compares are normalised, and the normalisation is pinned by a
    lane that spells a Windows path.

- **AC42** Every region of the shell MUST fit the window it is given, or scroll,
  rather than draw an overflow stripe. A stripe is not a cosmetic warning: it is
  painted OVER the content that did not fit, which at 300 px tall was the way to
  Settings. Measured on 2026-12-07 on the real app at three sizes, all with no
  user action beyond opening the window:
  * the navigation rail's `Column` — two headings, four 40 px destinations, a
    divider and the developer note — overflowed by 8 px at 1024x420, 68 px at
    1024x360 and 128 px at 1024x300. Its destinations now scroll, with the note
    pinned, so nothing is dropped.
  * the empty timeline's fixed 46 px view-control row overflowed the region it
    was given by 9 px at 640x360 with a 200 % text setting. The populated branch
    of the same widget ALREADY guarded that row behind `maxHeight >= 60`; the
    empty branch did not, so every new project on a short window opened with a
    stripe. The row is now dropped when the region cannot hold it, and the same
    controls remain in the timeline's `+` menu.
  * the media panel inside the tool column is five stacked rows — title, action
    buttons, search field, count, empty-state sentence — and at 1024x360 with a
    200 % text setting the column was given 114.6 px, so the panel overflowed by
    45 px over the empty state's own hint. It now drops the title, the search
    field and the count when there is no room for them, and its empty state and
    action row scroll. Nothing that imports a file is ever dropped; the axis
    that yields is the convenience over the list.
  * the compact editor splits the workspace 4:2 between the viewer and the
    timeline, which is right on a window that has room for both. At 320x440 with
    a 200 % text setting the two bars above the workspace and the tool dock below
    it left 197 px, so the timeline was given 18 and its empty state drew three
    buttons below its own clip: tapping one was answered `not_hittable …
    covered by RenderDecoratedBox`. Nothing threw, so a lane that only looks for
    exceptions would not have found it. Below 360 px tall AND above a 130 % text
    setting the timeline now takes two thirds, because the work is in the
    timeline; the viewer at 65 px still shows the frame. The viewer gained two
    tiers of its own for the same reason: under 120 px it drops the scrub row
    (the timeline's ruler still drags the playhead) and under 90 px the transport
    (the full-screen view and the timeline's transport both still offer play), and
    its clock labels and position readout are dropped at widths under 340 and 400
    px — the pair of clocks alone needed 316 px of a 296 px panel, `A RenderFlex
    overflowed by 105 pixels on the right.`
  * a DIALOG is the one surface a person cannot scroll out of, so a dialog whose
    content is a `Column` must pass `scrollable: true` or its lower fields are
    unreachable — the actions are drawn, the form above them is clipped, and
    nothing in the frame says so. Measured 2026-12-07 on the real app and in
    widget lanes: the sequence output form needed 48 px more than 320x440 at a
    NORMAL text setting (228 px at 150 %, 248 px at 640x360 with 200 %), so the
    shutter field it exists for was below the fold on the phone the sequence was
    made on; the rename form needed 24 px more than 320x440 at 200 %. Every
    dialog in the app whose content is a `Column` now carries `scrollable: true`,
    and a lane keeps it that way for the family rather than for the two that
    were measured.
  * the sequence panel's header and counts line are fixed rows above an
    `Expanded` track list, so a panel shorter than both overflows before the
    list is reached: at 1024x360 with 200 % text the rail was given 114.6 px and
    the column overflowed by 98 px, pushing the LIST off the bottom. The counts
    line is dropped below 160 px of height — the header still names the sequence
    and still holds every action — and the empty state scrolls, because its
    sentence plus three "Add … track" buttons needed 2 px more than the phone
    left it at 200 % text.
  * FULL SCREEN is the one surface with no second place to look. Its transport
    row is four 44 px targets, a time readout, an end label and a speed chip —
    about 436 px — and at 320 wide with a 200 % text setting it drew `A
    RenderFlex overflowed by 148 pixels on the right.`, which put the way out
    past the edge. Below 400 px the readout and the end label go (the scrubber
    above already says where the playhead is) and every control a person presses
    stays at its 44 px floor.
  * the keyboard shortcut sheet was a fixed 520x460 box. At 320x440 with a 200 %
    text setting the dialog's own column overflowed by 8 px
    (`constraints: BoxConstraints(w=240.0, 0.0<=h<=392.0)`) — the last rows were
    clipped AND the Close button was drawn over them. It is now `scrollable: true`
    with a `Column` body (a `ListView` cannot answer the intrinsic width that
    path asks for; with one, the sheet threw sixteen times) and its rows are
    keyed by action PLUS an ordinal, because `⇧ ←/→` and `,/.` are both "Step one
    frame" and keying by action alone gave two rows one key.
  * the WIDE editor's tool rail has the same shape one step over, and the same
    1024x360 window at 200 % text found two: the motion panel's fixed 38 px header
    above an `Expanded` list and a pinned action row overflowed by 34 px in a
    114.6 px column (the tab strip above already names the panel, so the header is
    the row that goes), and the meter's delivery-level and ceiling rows are plain
    `Row`s of `TextButton`s that drew 32 px and 7.4 px past a 248 px panel — the
    dB limits a person needs to set a ceiling. Both rows now scroll horizontally
    rather than losing the last control.
  * the shared row shape is now `OrWordsWithAction` in `widgets/or_widgets.dart`
    (`words`, `action`, `gap`, `stackBelow`): below `stackBelow` (460 px by default)
    the control goes UNDER the paragraph, start-aligned; above it the two sit side
    by side. Four panels used to spell this row out by hand and each spelled it the
    same wrong way.
  * a `DropdownButtonFormField` without `isExpanded: true` is as wide as its
    widest item. At 200 % text one engine label made the field draw `891 px` past a
    230 px box.
  * the SETTINGS screen — the one destination a person reaches to install a
    runtime or a companion tool — put a button beside every paragraph, and both a
    `Text` and an `OutlinedButton.icon` in a `Row` are unbounded. At 320 wide with
    a 200 % text setting: `A RenderFlex overflowed by 446 pixels on the right.` on
    the runtime line (a bare `Text` in a `Row`, `resource_center_panel.dart:188`),
    `… by 242 pixels` on the application-update row and `… by 116 pixels` on the
    speech-models row — an `OutlinedButton.icon` around two words is 300+ px at
    that scale — and `… by 731 pixels` on the companion-tools summary
    (`external_tools_panel.dart:664`), where the count of what this machine can
    run was drawn seven hundred pixels off its own panel. The resources panel now
    puts the action UNDER its paragraph below 460 px of row, the companion summary
    does the same, the per-row "check again" icon and the name/state line gave way
    (a `Wrap`, so both words stay whole), and every sentence in a `Row` is
    `Flexible`.
  A short window is not exotic — a laptop in landscape with a browser snapped
  above the app is 360 px of usable height — so a layout that assumes a tall
  window has an untested state on the commonest laptop.

- **AC43** Every control that writes a clip's geometry through the pointer MUST
  offer a pointer target of at least 24 px, and of 44 px on a compact
  window, while the mark it paints stays as it was. Measured 2026-12-07: the four
  geometry overlays in `apps/or_app/lib/screens/` used the mark's own size as the
  hit area — a transform corner and a mask corner were `12x12`, their rotate
  handles and the caption's resize square `16x16`/`12x12` — at both 1280x800 and
  390x300, so the only way to move a corner, resize a mask or turn a transform was
  to land inside a dozen pixels. `docs/design/design-language.md` asks for 24/44,
  and the timeline's trim handles had honoured it since they were written
  (`apps/or_app/lib/screens/editor_timeline_panel.dart`, `OrTouchTargets`); these
  four had not. The mark keeps its size inside a larger target (`Center` +
  `SizedBox`), so nothing about the drawing changed. A target MAY NOT grow past a
  third of the shape's shorter side (half for the caption's single corner),
  because a target that covers the shape swallows the interior drag that moves it
  — the same rule the trim handles follow, and `apps/or_app/test/viewer_handle_targets_test.dart`
  asserts both halves.

- **AC44** No sentence a person reads MUST interpolate an internal identifier
  — a clip id, media id, track id, job id, asset id, scene id, artifact id or a
  checkpoint path. Copy names the consequence instead: the file's name, the
  shot's place in the cut, `Shot 3 on track 1`, `A1`. Measured 2026-12-07: seven
  readable sentences still interpolated one, four of them in the window a person
  meets first (`apps/or_app/lib/screens/editor_media_library.dart`,
  `apps/or_app/lib/screens/editor_timeline_panel.dart`,
  `apps/or_app/lib/shell/app_shell.dart`'s delivery receipt and plan refusals,
  and `apps/or_app/lib/production/music_dialog.dart`'s duck-target list), even
  though `docs/design/ux-invariants.md` states the rule in one line and three
  earlier increments applied it surface by surface. A widget `ValueKey` is not
  copy: it exists so a lane can name a control instead of a person, and the scan
  skips it. Copy addressed to an assistant IS the contract and is exempt —
  `apps/or_app/lib/library/agent_edit_plan.dart` and
  `apps/or_app/lib/assistant/assistant_models.dart` name ids on purpose.
  `apps/or_app/test/identifier_copy_test.dart` reads every `lib/**/*.dart` and
  fails on a violation, so the rule is enforced by a lane rather than by each
  reader who happens to remember it.

- **AC45** A workflow that imports a file it produced MUST find that import by
  the newest match, and MUST place it at the shorter of the file's own duration
  and what it measured. Measured 2026-12-07: the music generator and the
  narrating workflow each carried a private copy of `_findImportedMedia` and
  `_mediaDurationMs` (`apps/or_app/lib/production/music_dialog.dart`,
  `apps/or_app/lib/production/voiceover_service.dart`), identical apart from the
  `widget.` prefix — two copies of a rule that decides WHICH library item is
  placed, where a disagreement places the take before the one just made and
  nothing in the repo would notice. One rule now lives in
  `apps/or_app/lib/support/imported_media.dart`.

- **AC46** The three viewer overlays — the transform box, the mask and the corner
  pin — MUST convert a pointer, keep a handle inside the stage and turn a point by
  the same rules, because they sit on one drawn frame and a disagreement of a pixel
  moves the wrong handle. Measured 2026-12-07: `_displaySize`, `_localPosition`,
  `_clampTo` and `_rotatePoint`/`rotatePoint` existed three times over, identical
  to the character, in `apps/or_app/lib/screens/viewer_transform_overlay.dart`,
  `apps/or_app/lib/screens/viewer_mask_overlay.dart` and
  `apps/or_app/lib/screens/viewer_corner_pin_overlay.dart`; they now live in
  `apps/or_app/lib/screens/viewer_overlay_geometry.dart`. The handle radius is a
  PARAMETER of the clamp, because each overlay has its own const and folding them
  would be a silent behaviour change.

- **AC47** A preference file MUST be replaced in one step under a name no other
  writer can be using, because more than one surface writes the same file in one
  process. Measured 2026-12-08: every store used a fixed `'${file.path}.tmp'`, and
  `editor-settings.json` is written by four `EditorSettingsStore` instances
  (`apps/or_app/lib/main.dart:41`, `apps/or_app/lib/shell/app_shell.dart:372`,
  `apps/or_app/lib/screens/settings_screen.dart:97`,
  `apps/or_app/lib/screens/editor_shell_preview_screen.dart:764`); two saves at
  once answered `PathNotFoundException: Cannot rename file to
  '…/editor-settings.json', path = '…/editor-settings.json.tmp'`, and every store
  swallows that failure so the preference is lost in silence. One rule now lives in
  `apps/or_app/lib/support/atomic_file.dart` and the assistant settings file —
  which truncated in place, with no temporary at all — uses it too. A unique
  temporary name is necessary and not sufficient: the Windows gate of 2026-12-08
  failed the twenty-writer lane with `PathAccessException: Cannot rename file to
  '…/editor-settings.json' (OS Error: Access is denied, errno = 5)` while Debian and
  macOS passed, because Windows refuses a second rename onto a destination another
  write holds. Writes to one path are therefore serialised inside the process,
  where the four stores live; two processes writing one preference file still
  race, and there is one app per user.

- **AC48** A panel that reads on a keystroke MUST NOT let an older answer write
  the surface a newer question is on. Measured 2026-12-08: the Effects panel's
  `_load` (`apps/or_app/lib/screens/effect_browser_panel.dart`) wrote the entry
  list unconditionally after awaiting, so a slower earlier query landing after a
  later one drew the wrong library under the newer query text — while two sibling
  panels already guarded their reads with a generation counter
  (`apps/or_app/lib/screens/editor_inspector_panel.dart:445`,
  `apps/or_app/lib/screens/clip_animation_panel.dart:53`).

- **AC49** Every catalogue panel that reads on a keystroke MUST carry the
  generation guard of AC48, on its failure path as well as its success path.
  Measured 2026-12-08: `apps/or_app/lib/screens/asset_catalog_panel.dart` read on
  every keystroke with no debounce (`onChanged: (_) => _load()` at `:153`) and
  wrote its entries unconditionally after awaiting, so a stale success drew the
  wrong entries under the newer query and a stale FAILURE claimed the catalogue was
  broken for a query the person had already left.

- **AC50** A measurement two workflows both need MUST be computed once, and a
  refusal MUST be reported as a reason the caller can name in its own words.
  Measured 2026-12-08: the local narrator and the cloud voice providers each
  carried a character-identical walk over a WAV's RIFF chunks
  (`apps/or_app/lib/production/voiceover_service.dart:471`,
  `apps/or_app/lib/production/cloud_voice_service.dart:601`) that both fed the
  length of a placed clip; they now share
  `apps/or_app/lib/support/wav_duration.dart`, which reports
  `WavFormatProblem.notRiffWave | noPcmFormat | not16BitPcm` and leaves each
  workflow to say it to its own reader.

- **AC51** A row shape that more than one Settings panel draws MUST be one
  widget, and a property two panels genuinely choose differently (a label width, a
  type size) MUST be a parameter rather than a constant. Measured 2026-12-08: a
  body-hash scan found the loading line in four panels, the label-beside-value row
  in two (96 px against 132 px, and disagreeing type sizes) and the
  icon-beside-words-and-an-action row in two, all byte-identical. They are now
  `OrLoadingLine`, `OrFactRow` and `OrIconRow` in
  `apps/or_app/lib/updates/or_panel_rows.dart`.

- **AC52** Reading an untrusted protocol message MUST be one rule per shape,
  shared by every reader in the same feature. Measured 2026-12-08: the ACP client
  and the assistant controller each carried their own `_asMap` (identical to the
  character) plus an `_asList` and an `_integer`, every one of them answering a
  default rather than throwing because a throw there lands inside a stream listener
  where nothing catches it. They now share
  `apps/or_app/lib/assistant/acp_json.dart`.

- **AC53** A size on screen MUST come from one rule per unit, including the
  roundings two surfaces genuinely choose differently. Measured 2026-12-08: five
  places divided by `1024 * 1024` by hand
  (`apps/or_app/lib/updates/resource_center_panel.dart:331`,
  `apps/or_app/lib/updates/runtime_setup_panel.dart:266`,
  `apps/or_app/lib/shell/app_shell.dart:5043`, `:5397`, `:5500`), and two of them
  rounded the total up on purpose while the others used one decimal. They now call
  `mibLabel`, `wholeMib`, `transferProgressLabel` and `downloadProgressLabel` in
  `apps/or_app/lib/support/byte_size.dart`, which keeps the round-up as its own
  named rule.

- **AC54** A track MUST be named by one rule, and a track KIND MUST have one
  word, wherever a row or a header names one. Measured 2026-12-08: the numbering
  existed in three places — `apps/or_app/lib/support/timeline_labels.dart` plus a
  private loop in `apps/or_app/lib/screens/editor_shell_preview_screen.dart:4577` —
  and the four kind words in two
  (`apps/or_app/lib/screens/editor_timeline_panel.dart:3424`,
  `apps/or_app/lib/screens/sequence_contents_panel.dart:599`). Both pairs agreed,
  which is how a copy survives until one side learns a kind the other does not.
  `trackKindLabel` now lives beside `timelineTrackLabels`.

- **AC55** A licence row that names a folder MUST name one that exists, and its
  claims about that folder MUST be checkable from the tree. Measured 2026-12-08:
  `apps/or_app/lib/library/content_credits.dart` told a person the two bundled fonts
  lived at `assets/fonts/inter` and `assets/fonts/bevietnampro`; neither directory
  exists — the faces are embedded from `crates/or_render/assets/fonts/` by
  `include_bytes!` (`crates/or_render/src/text.rs:16-21`) and the bundle's
  `FontManifest.json` carries only `MaterialIcons`.

- **AC56** A path MUST be named by one rule, on every platform and in every
  surface. Measured 2026-12-08: five call sites answered "what is this file
  called" three different ways — `apps/or_app/lib/screens/workspace_panel.dart:36`,
  `apps/or_app/lib/assistant/assistant_panel.dart:540`,
  `apps/or_app/lib/assistant/assistant_settings.dart:547`,
  `apps/or_app/lib/updates/update_installer.dart:236`,
  `apps/or_app/lib/shell/motion_materialize_dialog.dart:433` — disagreeing on `/`,
  on `''` (one threw `StateError`) and on a Windows path read on Linux.
  `apps/or_app/lib/support/file_name.dart::fileNameOf` is that rule.

- **AC57** One bridge type per shape. A list and a selection of the same model MUST
  cross the bridge as one type; a second declaration with the same fields and its own
  conversion function is not a different claim about the data. Measured 2026-12-08:
  `crates/or_app_bridge/src/api/views.rs:95` and `:110` declared
  `ProjectTranscriptionModelView` and `ProjectTranscriptionModelOptionView` with the
  same ten fields, and `apps/or_app/lib/project/project_gateway.dart:1306` folded both
  into one Dart class through two identical converters. Regenerating after the
  deletion removed 284 generated lines.

- **AC58** A published function MUST have a caller. A `pub fn` in a crate is a promise
  that some surface keeps; one nothing calls is either a missing caller or a door that
  should go, and a document that cites it makes the second case worse because the reader
  plans around a capability that does not exist. Measured 2026-12-08: a name count over
  `crates/` found sixteen published functions with no caller anywhere — among them
  `uses_grid` (whose doc existed so a docs claim could not drift) and
  `MediaItem::without_asset_id` (cited by section 73 of the evidence page as how a credit
  is dropped). They were removed and
  `crates/or_core/tests/public_doors.rs` counts the names on every run.

- **AC59** One spelling of a digest. Turning bytes into lowercase hex MUST be one
  function that takes FINISHED bytes, so a streamed hash and a whole-buffer hash use the
  same rule; a writer that calls `sha256_hex` on a digest has hashed it twice, and a wrong
  digest still looks like a digest. Measured 2026-12-08: five files carried the loop
  themselves (`crates/or_motion/src/library.rs`,
  `crates/or_app_bridge/src/api/motion_library.rs`,
  `crates/or_app_bridge/src/transcription.rs`, two sites in
  `crates/or_core/src/render_snapshot.rs` and one in `crates/or_core/src/render_plan.rs`).
  `or_core::hex_lower` is that function. A crate that sits outside `or_core` by design
  (`or_ai`, `or_whisper_provider`) MAY keep its own loop, and MUST say so where it is
  written.

- **AC60** A preference that is offered MUST be observed. Where a control
  exists to change what the interface draws, the drawing MUST read that value, and a
  door an invariant names MUST exist and be reachable. Measured 2026-12-08: the editor
  computed `_RightPanelTabs.showInspector` from three conditions and the painter never
  read it, so `show_inspector` (Settings key `settings-show-inspector`) changed a
  boolean nothing observed while `docs/design/ux-invariants.md` promised the Inspector
  tab "hidden unless the user enables Show inspector panel in Settings or opens it from
  the palette" — and the palette had no such entry, because `showInspectorPanel()` had
  no caller at all. A tab that is currently selected stays drawn, so the rail can never
  hide the surface the person is looking at.

- **AC61** A gate script MUST decode a document with an explicit encoding. A read
  without one uses the host default, so the same tree passes on a UTF-8 host and
  raises on a cp1252 one — a defect that only one of the three hosts can see.
  Measured 2026-12-08: `scripts/check_doc_routing.py::audit_evidence_months` read
  the month index with `index.read_text()` while the two neighbouring reads in the
  same file already named UTF-8 with a comment explaining why; a receipt row
  holding a UTF-8 curly quote then made the Windows gate die with
  `UnicodeDecodeError: 'charmap' codec can't decode byte 0x9d in position 548`
  while Debian and macOS passed the identical revision. Every script that judges
  the repository tree names its encoding, and a lane simulates the Windows default
  so the regression is visible on a UTF-8 host.

- **AC62** A public member the window declares MUST have a caller. A declaration
  that only compiles — a public alias of a rule the file already uses privately, a
  plural helper beside the singular one the buttons call — is a door with no handle:
  a reader cannot tell nobody enters it. Every member MUST be reachable from the
  window, its widget lanes, its integration lanes or the UI scenarios (`_`-prefixed
  members and framework overrides excepted), and a lane MUST fail when one is not.
  Measured 2026-12-08: the same audit that removed sixteen Rust functions (section
  120) run over `apps/or_app/lib` found six dead members, two of them public aliases
  of a private rule (`labelFor`, `projectTransitionEasing`).


- **AC63** Every preference file the app keeps MUST be replaced in one step, so a
  reader sees either the previous document or the new one and never a truncated one.
  A store whose `load()` answers an empty list for a document it cannot parse MUST NOT
  write in place: the empty list is indistinguishable from "the person has nothing
  saved", so a half-written file reads as data loss rather than as an error. Measured
  2026-12-08: `apps/or_app/lib/library/creative_direction_store.dart` still wrote with
  `writeAsString`, and a reader looping over `load()` while twelve saves ran caught a
  truncated document seven times — the one preference store the atomic-write change
  (§104) missed, which is why the lane is written against the READER rather than
  against the writer's temporary name.

- **AC64** Every text token in `OrColors` MUST hold ≥4.5:1 against **every** fill a row
  of text can sit on, including the two state fills `surfaceHover` and
  `surfaceSelected` — the theme sets `hoverColor` to one and twelve surfaces paint rows
  with the other, so the resting fills are not the only place a sentence is read. A lane
  MUST compute the ratios rather than trust the comment beside the constant, MUST anchor
  its own arithmetic to two known answers, and MUST NOT apply the rule to
  `motionSceneSwatches`, which paints artwork rather than text. Measured 2026-12-08:
  `textMuted` read 4.45:1 on `surfaceHover` and 4.26:1 on `surfaceSelected`, `danger`
  4.48:1 on `surfaceSelected`, while the constant's own comment claimed 4.5:1.

- **AC65** A value that tells a person where to go — a download address, an install
  link — MUST be stated once, beside the declaration it describes, and every surface
  that shows it MUST read that statement. A copy in a widget's DEFAULT parameter is the
  worst place for it, because no call site supplies it, so the copy is the only value
  that can ever reach a person and nothing can compare it to the original. A lane MUST
  pin the address a panel offers to the address the app itself prefers, or a person
  following the panel's link installs something the app then does not start. Measured
  2026-12-08: four surfaces carried the DeepSeek Harness address, two of them as
  never-supplied defaults.

- **AC66** A refusal a build gives about its own capability — "this build has no file
  picker", "this host cannot…" — MUST be stated once, beside the platform rules, and each
  screen that shows it MUST read that statement rather than declare its own copy. Two
  `const` declarations of one sentence are worse than a shared string: nothing compares
  them, so a wording change reaches one screen and leaves the other saying something
  else about the same build. A lane MUST fail when a screen spells the sentence itself.
  Measured 2026-12-08: `home_screen.dart` and `projects_screen.dart` each declared
  `const androidMessage`, and the Home welcome panel passed the sentence a third time as
  a literal.

- **AC67** When one event is described in two places — the client that raises it and
  the panel that lists it, or two surfaces that start the same job — the sentence MUST
  have one owner, and each place MUST read it. Two spellings of one event with nothing
  comparing them is the same defect as a duplicated rule: the day one copy changes, the
  same exit or failure is described two ways where a person reads about it. A lane MUST
  read the rule rather than the call sites, or a change that reaches one caller passes.
  Measured 2026-12-08: the ACP client and the assistant controller each built the
  stopped-harness sentence, and two motion surfaces passed the same render fallback as a
  literal.

- **AC68** A shape whose height is chosen from the text it contains MUST be a MINIMUM, not
  a fixed value, and any threshold that decides what a panel has room for MUST scale with
  the text scaler rather than being a constant measured at one setting. Lanes that cover
  text size MUST include the largest setting the platforms offer (3.0), not only 2.0:
  every scale lane in this repository ran at 2.0, which is why a fixed-60 px bottom bar
  and a constant-180 px panel threshold both passed until a person chose the largest
  setting. Measured 2026-12-08: `A RenderFlex overflowed by 11 pixels on the bottom` on
  all four compact destinations, then `43 pixels` in the media panel once the bar was
  fixed.

- **AC69** Every box in the application's own chrome — a tab, a title bar, a save-state
  marker — MUST take its width from what the window gives it, not from a value chosen at
  one text setting. Where the item cannot shrink, the surface MUST give up the item that
  carries the least (a wordmark over a project name; a full label over a state dot) rather
  than clipping the one a person needs. Measured 2026-12-08 at `text_scale: 3.0` on
  1440x900: a right-rail tab overflowed by 34 px and 8.6 px, the top bar's wordmark by
  7.4 px, and the save-state word by a further 24 px once the wordmark was fixed.

- **AC70** A height budget written in LINES — how many lines an input may grow to before
  it scrolls — MUST be divided by the text scaler, because the panel's height is written in
  pixels and the two must move in opposite directions. A fixed header inside a `Column`
  whose flexible child carries the content MUST be a minimum, not a height, or the header
  draws past the panel's own bottom. Measured 2026-12-08 at `text_scale: 3.0` on a 320x440
  window: a six-line composer measured 291 px inside a 440 px panel and the header column
  overflowed by 89 px; at 2.0 both fit.
- **AC71** A dialog on a phone MUST give its list at least one full row at the largest text
  setting: a title above the list MUST be bounded to one line, and the gaps around it MUST
  tighten with the scaler rather than staying fixed. A row MUST stack a trailing caption
  under its label when the two cannot share the width, because a caption that says what a
  destination IS decides whether the person picks it. Measured 2026-12-08 on a 320x440 window
  at `text_scale: 3.0`: the command palette gave its list `(56,160)-(264,400)` while the last
  row ran to 460, so the row's centre at y=402 was outside the dialog's clip and the harness
  refused the tap; the label and the caption on one line overflowed by 37 px at the same size.
- **AC78** An id the page must invent before a command can run MUST be a version 4 UUID in
  the core's spelling — the engine validates v4 and answers `INVALID_CLIP_ID` otherwise, which
  reads like a permissions problem — and MUST come from ONE generator, not a package per call
  site.
- **AC76** A timeline edit MUST be the window's command with the window's arguments: a clip
  move names `timeline.clip.move` with exactly `{clip_id, track_id, timeline_start}`, and a
  group drag is ONE `timeline.clips.move` with a delta, because five commands would cost five
  undos and could stop half-applied. Every command id the browser gateway names MUST be one
  `or_core::command_catalog()` publishes, checked by scanning the Dart file — a typo there is
  `UnknownCommand` at runtime, not a compile error.
- **AC75** A lane that cannot run on a host MUST be skipped by MEASUREMENT, not by a
  declaration in that host's environment: a canary lane with one assertion MUST decide it,
  and the report MUST name the lane in `skipped` and say `partial`. A canary that passes and
  a lane that then fails is a real failure and MUST fail the gate.
- **AC74** The transport on the page MUST be the window's transport: play, pause, seek,
  one-frame steps and the six speeds, each one request to one route
  (`POST /api/preview/transport`), answered with the SAME state body
  `GET /api/preview/state` answers so a page that just played and a page that just asked
  cannot disagree about the playhead. A verb the window does not have MUST be refused by
  name rather than approximated, and a refused verb MUST keep the host's code.
- **AC73** A write the window offers MUST be a write on the page: a verb that edits the
  project (rename, undo, redo) MUST reach the host's own command channel rather than throw,
  and its refusal MUST keep the host's code so the ONE sentence table owns the words — a
  second copy of a message in the remote gateway is the defect
  `apps/or_app/test/gateway_refusal_surface_test.dart` exists to catch. Measured 2026-12-09:
  before this, `Ctrl+Z` on the page came from `RemoteProjectGateway.noSuchMethod` and threw
  `UnsupportedError` after the editor had already drawn, so the shortcut a person was taught
  did nothing and said nothing.

## Test mapping

| Criterion | Check | Kind |
|---|---|---|
| AC62 | `apps/or_app/test/no_dead_doors_test.dart` — `every public member the window declares is reachable` reads `lib/**/*.dart`, skips framework overrides, `_`-prefixed members and the framework's own method names, then counts whole-word mentions across `lib`, `test`, `integration_test` and `../../scripts/ui_scenarios`; floors `sources > 100` and `declarations > 300`. It judges TOP-LEVEL functions too, under the same rule and the same count, and it skips a line whose first word is a statement (`return`, `await`, `throw`, …) because such a line calls a function rather than declaring one. **Proven red** twice, once per half: re-adding `toggleBladeMode` answers `these doors open nothing: toggleBladeMode (lib/screens/editor_shell_preview_screen.dart:2516)`, and restoring `assetKindLabel` answers `these doors open nothing: assetKindLabel (lib/library/asset_kinds.dart:28)` | unit |
| AC61 | `python3 scripts/test_check_doc_routing.py` — `test_a_month_index_skips_an_index_the_host_cannot_decode` patches `Path.read_text` to answer cp1252 when no encoding is given (the trick the bullet-index lane above it already used) and puts a curly quote in a receipt row; **proven red** by restoring `index.read_text()`: `UnicodeDecodeError: 'charmap' codec can't decode byte 0x9d in position 92` / `FAILED (errors=1)`. The real Windows gate failed the same way before the fix (`UnicodeDecodeError … in position 548`) and passed after it | unit |
| AC60 | `apps/or_app/test/widget_test.dart` — `the inspector tab waits for the palette, as the invariants say` (both tabs while the assistant starts, Inspector gone once it is ready, the palette entry `command-show-inspector-panel` brings it back; **proven red** `Expected: no matching candidates / Actual: _KeyWidgetFinder:<Found 1 widget with key [<'editor-tab-inspector'>]>`) and `the inspector preference keeps the tab after the assistant is up` (a store saying `show_inspector: true` with an already-ready assistant; **proven red** by dropping the preference from the expression → `Found 0 widgets with key [<'editor-tab-inspector'>]`) | widget |
| AC59 | `cargo test -p or_core --lib digest` — `hex_is_lowercase_two_characters_a_byte` pins the empty case and `00 0f ff ab` → `000fffab`; `a_digest_is_the_hex_of_the_bytes_it_hashed` compares `sha256_hex(b"or")` with `hex_lower(&Sha256::digest(b"or"))`, so a `sha256_hex` that hashed twice cannot pass on length alone. **Proven red** by making `hex_lower`'s table uppercase: `left: "000FFFAB" right: "000fffab"`. `cargo test --workspace` 98 `test result: ok` blocks, `cargo tree -p or_motion` no longer carries `sha2` | unit |
| AC58 | `cargo test -p or_core --test public_doors` — reads every `.rs` under `crates/`, collects the `pub` `fn` declarations outside `#[cfg(test)]` (tracked by brace depth, not by "everything after the marker"), drops any name declared twice, counts whole-word occurrences with comments and trailing `//` prose stripped, and fails on a name that reaches zero; floors `declarations > 600` (797 when written) so a broken reader cannot pass by scanning nothing. **Proven red** by appending `pub fn a_door_no_one_opens() -> bool { true }` to `crates/or_runtime/src/lib.rs`: `these public functions are declared and used nowhere; either a caller is missing or the door should go: ["a_door_no_one_opens in …/crates/or_runtime/src/lib.rs"]`. Runs in 0.55 s | source scan |
| AC42 | `apps/or_app/test/widget_test.dart::the rail fits a short window without covering its last row` (1024x300: no render exception, every destination still reachable through `desktop-navigation-scroll`, and Settings can be scrolled to and opened) and `::an empty timeline on a short window keeps its first step` (640x360 at a 200 % text setting: no exception, and the compact dock is the way in) and `::a short wide window drops the empty timeline control row` (1440 px wide at 400, 360, 320 and 280 px tall: no exception and the empty line still drawn). **Proven red** by restoring either layout: the rail reports `Expected: null / Actual: FlutterError:<A RenderFlex overflowed by 128 pixels on the bottom.>` and the timeline `… by 9.0 pixels on the bottom.` `scripts/ui_scenarios/short-window.json` (1024x300, all four destinations, `RESULT: OR_UI=FAIL` on the old rail with `step 0 (pump) exception: None - A RenderFlex overflowed by 128 pixels on the bottom.`) and `scripts/ui_scenarios/short-window-compact.json` (640x360 at 200 %, fails on the old timeline branch at `step 3 (tap) exception: {'key': 'confirm-new-project'} - A RenderFlex overflowed by 9.0 pixels on the bottom.`), `scripts/ui_scenarios/short-window.json`'s sibling `scripts/ui_scenarios/short-window-media.json` (1024x360 at 200 %, fails on the old media panel at `step 3 (tap) exception: {'key': 'confirm-new-project'} - A RenderFlex overflowed by 45 pixels on the bottom.`) and `scripts/ui_scenarios/viewport-grid.json` (nine window shapes, four destinations each, one run) drive them in the running app. `apps/or_app/test/widget_test.dart::the empty media library keeps its own way out at 200 % text` (240 px panel: no exception, `media-search-clear` still drawn; proven red with `… by 52 pixels on the bottom.`) and `::a short media panel keeps both import buttons reachable` (320x90.6 at 200 %: no exception, both buttons still at a real height; proven red with `… by 172 pixels on the bottom.`) cover the media panel, and `::a phone with large text spends its height on the timeline` (320x440 at 200 %, mounted at a workable height and then shrunk: no exception, the timeline taller than the viewer, and at least 100 px of it; proven red with `… by 105 pixels on the right.` on the viewer's clock row) covers the compact split. `scripts/ui_scenarios/compact-editor-200.json` drives the whole phone journey at 200 % in the running app — it fails on the old split at `step 16 (tap) not_hittable: {'key': 'timeline-empty-add-audio'} - the centre … is covered by RenderDecoratedBox … tap would land on another widget and report success without acting`, which is what a person with large text met on their first project. `apps/or_app/test/dialog_fit_test.dart` covers the dialog family: `::the sequence output form fits the windows people have` (six window/text pairs; proven red with `… by 48 pixels on the bottom.`), `::renaming a sequence fits a phone at a large text setting` (proven red with `… by 24 pixels on the bottom.`) and `::every dialog that stacks its fields can scroll them` (reads `lib/`, requires more than eight such dialogs and reports any `AlertDialog` whose content is a `Column` without `scrollable: true`; proven red by deleting the line from the output dialog). `apps/or_app/test/sequence_contents_panel_test.dart::an empty sequence fits the room a phone leaves for it` and `::a short panel drops its counts line, not its controls` cover the sequence panel (proven red with `… by 637 pixels on the bottom.` and `… by 127 pixels`), and `scripts/ui_scenarios/sequence-output-phone.json` (shot opened at 800x900, window resized to 320x440, shutter set to 180 and read back from the panel) and `scripts/ui_scenarios/sequence-panel-short.json` (1024x360 at 200 %, fails on the old panel at `step 13 (tap) exception: {'text': 'Show sequence contents'} - A RenderFlex overflowed by 98 pixels on the bottom.`) drive them in the running app | widget + journey |
| AC42 | `scripts/ui_scenarios/fullscreen-phone.json` — the canvas journey opened at 1440x900 (the timeline's own clip is under the tool dock at a phone width, section 71), full screen entered, then `resize` to 320x440 at a 200 % text setting: no render exception, `fullscreen-play`, `fullscreen-skip-back`, `fullscreen-skip-forward`, `fullscreen-close` all drawn, the speed menu opens and 2× is selectable, and `fullscreen-time-readout` is absent because it is the row that gives way. **Proven red** by restoring the row: `step 21 (resize) exception: None - A RenderFlex overflowed by 148 pixels on the right.` `scripts/ui_scenarios/canvas-export-transport.json` (1440x900) and `scripts/ui_scenarios/fullscreen-short-200.json` (1024x360 at 200 %) still pass, so the wide transport and the playback controls are unchanged | journey |
| AC42 | `scripts/ui_scenarios/motion-library-text-200.json`, `scripts/ui_scenarios/motion-scene-edit-text-200.json` (the library plus the scene editor at that scale) + `apps/or_app/test/motion_library_test.dart::a phone at 200 % text keeps the assets below the starters` — at a 200 % text setting the four bundled starters are one sideways-scrolling row (`motion-starter-strip`, under 160 px tall) instead of a `Wrap` that takes the whole list viewport and hides every asset (**proven red** twice: `Multiple exceptions (2)` in the widget lane and `not_found: {'key': 'motion-starter-strip'}` at step 9 of the journey) | journey + widget |
| AC42 | `scripts/ui_scenarios/export-phone-200.json` — the whole export question at 320x440 with a 200 % text setting: the dialog opens on a saved project with a clip, `Continue` is reachable, the encode completes, the receipt sentence `Exported export.mp4` appears and the run log carries no overflow. Closes the 11 px report that could not be attributed (evidence §96) | journey |
| AC42 | `apps/or_app/test/dialog_fit_test.dart::every dialog that stacks its fields can scroll them` — a scan of every `AlertDialog` whose `content:` holds a `Column` (44 today, floor 30), whether the column is bare or wrapped in a `SizedBox`/`ConstrainedBox`/`Padding`, each of which must be `scrollable: true` or hold a scroll view (**the scan reached only the bare shape before 2026-12-07, which is how §94 escaped it**) | source scan |
| AC42 | `apps/or_app/test/media_provenance_row_test.dart::the origin dialog fits a phone at 200 % text` — a companion tool's record opened at 320x440 with a 200 % text setting: no overflow, every path in it (`source-project`, `manifest`, `command`, `record`) reachable by scrolling, and Close still drawn (**proven red** with `overflowed by 192 pixels on the bottom`) | widget |
| AC42 | `apps/or_app/test/motion_library_test.dart::the expanded editor fits a phone at 200 % text` — the expanded motion scene editor opened at 320x640 with a 200 % text setting: no overflow, and the add-text, add-asset, select-all and close controls all still drawn (**proven red** with `overflowed by 16 pixels` on the canvas-beside-properties row, which hid a `576 pixels` action row once it was fixed) | widget |
| AC42 | `apps/or_app/test/inspector_scale_test.dart::no inspector row draws past the panel at 200 % text` — the inspector mounted at the 304 px width the rail gives it, at a 200 % text setting, scrolled from top to bottom: no overflow from any row (**proven red** with `overflowed by 206 pixels` on the colour-wheels header, `49 pixels` on each curve footer and `46 pixels` on the corner-pin row), and `apps/or_app/test/settings_screen_test.dart::the resources placeholder fits a phone at 200 % text` + `::the diagnostics placeholder fits a phone at 200 % text` cover Settings (proven red with `509` and `622 pixels`), `apps/or_app/test/automation_editor_test.dart::the header wraps rather than drawing past the graph` covers the automation graph's header in its fixed width (proven red with `46 pixels`), with `apps/or_app/test/cloud_voice_service_test.dart::a phone at 200 % text keeps the key and voice controls` measuring the cloud voice panel in the 254 px column Settings actually gives it (proven red with `34 pixels`) | widget |
| AC42 | `apps/or_app/test/widget_test.dart::undoing nothing says the same thing from every surface` — with no edits made, `Undo Project Change` and `Redo Project Change` from the command palette each show `projectErrorMessage`'s own sentence, and the shell's second wording for the same refusal is ABSENT (**proven red** against the deleted branch) | widget |
| AC42 | `apps/or_app/test/runtime_setup_panel_test.dart::a short wide window keeps the runtime numbers inside the row` — Settings' runtime setup at 1024x360 with 200 % text: no render exception, `tools-speech-install` and `tools-tts-engine` still drawn (**proven red** with `… by 27 pixels on the right.`); the shared `OrWordsWithAction` row now caps its action at 55 % of the row | widget |
| AC42 | `apps/or_app/test/cloud_voice_service_test.dart::a phone at 200 % text keeps the key and voice controls` — the cloud voice settings panel at 320x640 with 200 % text: no render exception, and the key field, Save, Test and `cloud-voice-clone-create` all still drawn (**proven red** with `Multiple exceptions (3)`, the longest `… by 326 pixels on the right.`) | widget |
| AC42 | `apps/or_app/test/widget_test.dart::a snackbar action stays readable on a phone at 200 % text` — the shared snackbar at 320x440 with 200 % text, once per host label (`Show in Explorer`, `Show in Finder`, `Show in Files`, `Reveal`): no render exception, the action's own text drawn, and the message still drawn (**proven red** with `… by 306 pixels on the right.`); the action now lives in the content, not in `SnackBar.action` | widget |
| AC42 | `apps/or_app/test/voice_recorder_test.dart::a phone at 200 % text keeps the record button on the dialog` — the record dialog at 320x640 with 200 % text: no render exception, `record-voice-toggle` drawn, scrolled into view and pressed so the take actually starts (**proven red** with `… by 24 pixels on the bottom.`) | widget |
| AC42 | `apps/or_app/test/voiceover_dialog_source_test.dart::a phone at 200 % text keeps the local server controls` — the voiceover dialog's local-server branch at 320x640 with 200 % text: no render exception, and all six controls (`voiceover-local-url`, `-connect`, `-choose-clip`, `-record-clip`, `-clone-name`, `-enroll`) still drawn (**proven red** with `… by 358 pixels` and `… by 117 pixels on the right.`) | widget |
| AC42 | `apps/or_app/test/asset_catalog_panel_test.dart::a phone at 200 % text keeps the licence and the add button` — the catalogue row at 320x640 with 200 % text: no render exception, `Paid videos OK`, `asset-catalog-add-or-sfx-tick` and its `Add to project` label all still drawn (**proven red** with `… by 469 pixels on the right.` from `asset_catalog_panel.dart:251`). The row now uses `OrWordsWithAction`, the same helper sections 81–83 introduced | widget |
| AC42 | `apps/or_app/test/workspace_panel_test.dart::the reading line fits a phone at 200 % text` — the Projects list's loading row at 320x640 with 200 % text: no render exception, `workspace-loading` and its sentence both drawn (**proven red** with `… by 224 pixels on the right.` from `workspace_panel.dart:131`). A scanner over `apps/or_app/lib` finds 37 `Row`s holding a bare `Text` with no `Flexible`; each was probed at 320 wide with 200 % text and this was the only one that overflowed with its real content | widget |
| AC42 | `apps/or_app/test/runtime_setup_panel_test.dart::a phone at 200 % text keeps every runtime action on screen` — the runtime panel at 320x640 with 200 % text: no render exception, `tools-speech-install` and `tools-tts-engine` both drawn and `Not installed` still readable (**proven red** with `518`, `735` and `739 pixels on the right`). `apps/or_app/test/user_asset_panel_test.dart::a phone at 200 % text keeps the add button on the panel` — the user-asset panel at the same size and scale with one entry: no exception, `user-asset-add` and its `Add a file` label still drawn (**proven red** with `34` and `863 pixels on the right`). The four `DropdownButtonFormField`s that lacked `isExpanded` (runtime engine picker, both `music_dialog.dart` pickers, the user-asset kind picker) were fixed with them — a field without it is as wide as its widest item, which at 200 % was `891` px of overflow for one engine label | widget |
| AC42 | `apps/or_app/test/resource_center_test.dart::a phone at 200 % text keeps every action beside its words` — the resources panel at 320x640 with a 200 % text setting: no render exception, `resource-update-check` still drawn with its full `Check for updates` label, and the sentence about the public releases still on screen (**proven red** with `… by 446 pixels on the right.`, `… by 105 pixels` and `… by 232 pixels`). `apps/or_app/test/external_tools_panel_test.dart::a phone at 200 % text keeps the panel summary on screen` — the companion panel at the same size and scale: no exception, `companion-tools-summary` and `companion-tools-refresh` both drawn with the words `ready on this machine` (**proven red** with four lengths: `731`, `674`, `8.6` and `77 pixels on the right.`) | widget |
| AC42 | `apps/or_app/test/motion_library_test.dart::a short rail keeps the panel actions under the list` — a 264x114.6 panel: no render exception, `motion-add-text` and `motion-add-asset` still drawn, and `motion-library-import-scene` absent because the header is the row that gives way (**proven red** with `… by 34 pixels on the bottom.`). `apps/or_app/test/meter_panel_test.dart::the master rows scroll rather than draw past a narrow panel` — a 248 px panel with a loudness correction and a master ceiling set: no exception, and every delivery-level and ceiling-limit button still built (**proven red** with `… by 78 pixels on the right.` and `… by 58 pixels on the right.`). `scripts/ui_scenarios/wide-rail-short.json` walks all six rail panels at 1024x360 with 200 % text and is the journey that found both; on the old panels it fails at `step 18 (tap) exception: {'key': 'editor-tool-motion'} - A RenderFlex overflowed by 34 pixels on the bottom.` and at `step 26 (tap) exception: {'key': 'editor-tool-levels'} - Multiple exceptions (2)` | widget + journey |
| AC42 | `apps/or_app/test/shortcut_sheet_test.dart::the sheet fits a phone at a large text setting` — 320x440 at a 200 % text setting: no render exception, every group's title still in the sheet, and Close still closes it. **Proven red** on the old fixed box: `Expected: null / Actual: FlutterError:<A RenderFlex overflowed by 8.0 pixels on the bottom.>` `::two bindings for one action both keep their own row` pins the duplicate-key fix (`shortcut-sheet-row-Step one frame` and `… #2`). `scripts/ui_scenarios/shortcut-sheet-phone.json` (320x440 at 200 %, opened through the command palette) drives it in the running app; it passes on BOTH the old and new sheet, because the harness pads the dialog differently — coverage, not proof, and the widget lane is the one that reproduces the overflow | widget + journey |
| AC42 | `apps/or_app/test/spectrum_panel_test.dart::both ends of the range are still readable on a narrow panel` — the meter's spectrum strip labels its lowest and highest band centre, and at a 200 % text setting a narrow panel cannot hold both on one line (measured 7.5 / 16 / 49 / 58 px past the edge at 304 / 296 / 240 / 254 px with 31 bands): no render exception at 240x700, and both `spectrum-low` and `spectrum-high` still drawn, because each end is a fact a wrap may move but never elide (**proven red** with `overflowed by 72 pixels on the right`) | widget |
| AC53 | `apps/or_app/test/byte_size_units_test.dart` — six lanes over the two units: a file on disk keeps the catalogue's `kB`/`MB`/`GB` spelling, a transfer is mebibytes to one decimal, a model past a gibibyte switches unit (and whole units can be asked for), a sentence naming a model size says whole mebibytes, a download that has not started says `Starting…`, and the model download rounds its total UP. **Proven red** by changing that `.ceil()` to `.floor()`: `Expected: '74 of 75 MiB' / Actual: '74 of 74 MiB'` | widget |
| AC52 | `apps/or_app/test/acp_json_test.dart` — eight lanes over the shared readers: a JSON object returns identical, a map with non-string keys is re-keyed, a non-map answers empty, a list of maps drops the non-maps, the list reader never throws, a fractional count truncates, a non-number counts as zero, and text is a string or nothing. **Proven red** by falling back too early: `Expected: {'1': 'one', 'two': 2} / Actual: {}` and `Expected: <42> / Actual: <0>` | widget |
| AC51 | `apps/or_app/test/panel_rows_test.dart` — five lanes over the three shared Settings rows: the loading line is one 16 px spinner with a 2 px stroke inside a 20 px box and takes a key; a fact row keeps the 96 and 132 px label widths its callers name; a value receives the key it is given; an icon row at 320 wide with 200 % text keeps its action inside the panel. **Proven red** twice: `dimension: 16 → 14` answers `Expected: <16> / Actual: <14.0>`, and swapping `OrWordsWithAction` for a plain row answers `A RenderFlex overflowed by 134 pixels on the right.` with the action at 454 of 320 | widget |
| AC50 | `apps/or_app/test/wav_duration_test.dart` — nine lanes over the one parser: a second of 44.1 kHz mono s16 measures a second, stereo halves the frames, a `data` chunk declaring more than it holds uses the bytes that are there, an odd-sized chunk between `fmt ` and `data` is skipped with its pad byte, the three refusal reasons are told apart (not RIFF/WAVE, no `fmt `, not 16-bit PCM), each workflow's wrapper names its own reader's sentence with its own exception type and code, and both agree on one file. **Proven red** by dropping the pad-byte skip: `WavFormatException(noPcmFormat)` on the odd-chunk lane | widget |
| AC49 | `apps/or_app/test/asset_catalog_search_test.dart` — two lanes releasing an injected `search`'s answers out of order: the newer entries stay and the older ones are absent, and an older read that fails draws no `asset-catalog-failure` over a newer answer. **Proven red** by dropping the guard: `Actual: _KeyWidgetFinder:<Found 0 widgets with key [<'asset-catalog-row-or-sfx-click'>]: []>` in both lanes | widget |
| AC48 | `apps/or_app/test/effect_browser_search_test.dart` — two lanes over a fake `loadEntries` whose answers are released out of order: the newer query's answer lands, then the older one, and the list must still show the newer result (and the older one must be absent); then the older read fails and no `effect-browser-error` may appear over the newer list. **Proven red** by dropping the generation check: `Actual: _TextWidgetFinder:<Found 0 widgets with text "Glow": []>` | widget |
| AC47 | `apps/or_app/test/atomic_file_test.dart` — five lanes: two `EditorSettingsStore`s saving at the same instant, twenty saving at once with no `.tmp` left behind and the file still parsing, a rename that cannot land leaving no debris, narration/welcome/delivery stores sharing the rule, and a reader always handed the whole file. **Proven red** by restoring the fixed temporary name: `PathNotFoundException: Cannot rename file to '…/editor-settings.json', path = '…/editor-settings.json.tmp'` in both concurrency lanes | widget |
| AC46 | `apps/or_app/test/viewer_overlay_geometry_test.dart` — five lanes over the one geometry the three overlays share: a quarter turn around a centre, four quarter turns returning the point, no rotation changing nothing, a point outside the frame landing exactly one handle-width plus two inside it, a point already inside untouched, and a frame smaller than the handle answering a point instead of throwing. `apps/or_app/test/viewer_handle_targets_test.dart` (AC43) still passes through the same path, which is the refactor's own claim | widget |
| AC45 | `apps/or_app/test/imported_media_test.dart` — nine lanes over the one lookup both audio workflows now share: the newest match wins even when an older row is the exact path, a same-named file elsewhere is still found, only the last page is read for a 251-item library (`offsetsAsked == [0, 151]`), a path absent from the library answers nothing, a file shorter than the measurement is placed at its own length, a shorter measurement is kept, no duration falls back to the measurement, and a container duration stands in when no audio stream was probed. **Proven red** by walking the page forwards: `Expected: 'newer' / Actual: 'exact-but-older'` in two lanes | widget |
| AC44 | `apps/or_app/test/identifier_copy_test.dart` — reads every `lib/**/*.dart`, takes the literal argument of `Text(`, `message:`, `label:`, `hint:`, `helperText:`, `errorText:`, `title:` and the three refusal funnels, and fails on an interpolation of `.clipId`/`.mediaId`/`.trackId`/`.jobId`/`.assetId`/`.sceneId`/`.artifactId`/`.checkpoint` or on the words `Clip ID`/`Media ID`/… Three lanes keep it honest: more than 80 sources (a reader that broke would pass for ever), more than 800 readable literals scanned (1 275 when written), and every allowance in its two-entry list still describing a sentence that exists, checked in BOTH directions. **Proven red** by restoring the clip tooltip from HEAD: `Expected: empty / Actual: ['lib/screens/editor_timeline_panel.dart:4433 Clip ID: ${clip.clipId}\n$contentDetails…']`. `apps/or_app/test/widget_test.dart::the export dialog opens the receipt its own sentence promises` presses the receipt half through the whole window: the row must read `Shot 3 on track 1` and `clip-moved` must be absent | widget (source scan) |
| AC43 | `apps/or_app/test/viewer_handle_targets_test.dart` — the four viewer overlays measured at 1280x800 and 390x300: every transform corner, mask corner, pinned corner and the caption's resize corner is at least `OrTouchTargets.minimum` (24) high on a wide window and exactly `OrTouchTargets.comfortable` (44) on a phone-sized one, and a mask corner on a 40 % mask over a 300 px stage is capped below 44 while a press in the middle still MOVES the mask instead of resizing it (**proven red** on the old overlays: `Expected: a value greater than or equal to <24.0> / Actual: <12.0>` for each of the four) | widget |
| AC41 | `apps/or_app/test/gateway_contract_test.dart` — reads the declarations out of `abstract interface class ProjectGateway`, asserts the reader still finds more than a hundred (a broken reader would pass for ever), and fails on any name mentioned nowhere but the two files that spell the contract; a second lane pins the reader with a positive control (`relinkCatalogueAsset` must read reached) and a negative one (an invented name must read unreached), which is what caught the lane searching its own source. **Proven red** by putting a door back that nothing calls: `Expected: empty / Actual: ['refreshCompositionSilently']`. A third lane, `the exclusion reads a Windows path as the file it is`, passes a `C:\Users\hp\or-verify\apps\or_app\test\gateway_contract_test.dart` literal and expects the exclusion to match — **proven red** by removing the normalisation, which reports `Expected: true / Actual: <false>`. That host-shaped failure was real: the Windows gate at `f13349b8` reported `Some tests failed … gateway_contract_test.dart: the gateway is the only place a declaration may live` while Debian and macOS were green | widget (source scan) |
| AC40 | `apps/or_app/test/library_screen_test.dart::a panel badge survives a phone-sized window` — the whole Library screen at 320x900 on its Text tab: `tester.takeException()` must be null and the first preset's own description sentence must still be on screen, so the badge moved rather than shrank. **Proven red** by restoring the row: `A RenderFlex overflowed by 255 pixels on the right` (and seven more lengths up to 255 px on the other cards). `scripts/ui_scenarios/library-compact.json` (18 steps at 320x440) drives the same tab in the running app and fails `step 10 (tap) exception: {'key': 'library-tab-text'} - Multiple exceptions (2) were detected during the running of the current test` on the old header; it passes on the new one and also reaches the Sound tab's licence sentence. `scripts/ui_scenarios/library-compact-scale.json` runs the same 320x440 journey at `text_scale: 2.0` — the old header fails it with `Multiple exceptions (7)` and seven distinct lengths (`79, 130, 159, 174, 206, 269, 273 pixels on the right`), the new one passes with no render exception | widget + journey |
| AC71 | `scripts/ui_scenarios/command-palette-phone-300.json` (320x440 at `text_scale: 3.0`: the palette opens, a search types, its first row is tapped and `Start here` is on screen) plus `apps/or_app/test/command_palette_scale_test.dart` (no overflow at the same size, and the preview row still offered). **Proven red** against `HEAD`'s palette: `step 4 (tap) not_hittable … covered by _ReusableRenderView`, and the widget lane reports `A RenderFlex overflowed by 37 pixels on the right. @ …/shell/command_palette.dart:283` | journey + widget |
| AC79 | `apps/or_app/test/remote_write_actions_test.dart::the three marker verbs: one generated id, one label, one removal` — `timeline.marker.add` with a v4 `marker_id`, an exact `{numerator, denominator}` time and a label; `timeline.marker.rename` with exactly `{marker_id, label}`; `timeline.marker.delete` with exactly `{marker_id}` | unit |
| AC80 | `apps/or_app/test/remote_write_actions_test.dart::a link leaves the group id to the core, and says which way` — `timeline.clips.link` with exactly `{clip_ids, unlink}` and no `link` key, so the group id stays the core's to mint; the leave gesture is the same command with `unlink: true`. **Proven red** by removing the override: `Unsupported operation: Symbol("linkTimelineClips") is not routed to the host yet` | unit |
| AC81 | `apps/or_app/test/remote_write_actions_test.dart::an added track carries a v4 id and schema 2` and `::a removal names the track, and a move names where it lands` — `timeline.track.add` with a v4 `track_id`, `kind` in its lowercase wire spelling and `schema_version: 2` (the only command the catalogue accepts two versions of); `timeline.track.remove` with exactly `{track_id}`; `timeline.track.move` with `{track_id, to_index}`. **Proven red** by removing the overrides: `Unsupported operation: Symbol("addTimelineTrack") is not routed to the host yet` | unit |
| AC82 | `apps/or_app/test/remote_track_state_test.dart` — `timeline.track.set_state` starts from the state the host reports (`timeline.tracks`), so a mute toggle still carries the grade, the gain, the bus, the 40 % share and the pre-fader tap it read; a restated grade is sent tagged (`{"kind", "parameters"}`) with `bypassed` as one bit per entry; an effect the app built itself is refused as `WEB_EFFECT_NOT_RESTATED` with nothing sent; leaving a bus zeroes the share and clears the tap, and joining one without naming a share is `10000`. **Proven red** twice: merging against defaults instead of the host's answer (`Expected: [{'kind': 'brightness'…}] / Actual: []`) and dropping the decoder's `effects` read (`Bad state: No element`). `apps/or_app/test/remote_timeline_tracks_test.dart::a grade the host stored is read back with its parameters` covers the decoder | unit |
| AC83 | `apps/or_app/test/remote_write_actions_test.dart::a moved marker keeps its id and sends only a new time`, `::a cleared frame rate sends null, not a missing key` and `::a shutter is a number of ten-thousandths, and the master is one stage` — `timeline.marker.move` with `{marker_id, timeline_time}`; `timeline.sequence.set_frame_rate` still carrying the key as `null` when the control is cleared (the argument reads key presence with an outer `Option`); `timeline.sequence.set_shutter` with `{fraction_basis_points}`; `timeline.sequence.set_canvas` with the same key-present rule for a cleared canvas; `timeline.master.set` with both master fields in one stage and `ceiling_millidecibels: null` meaning no limiter. **Proven red** by removing the frame-rate override: `Unsupported operation: Symbol("setTimelineSequenceFrameRate") is not routed to the host yet` | unit |
| AC84 | `apps/or_app/test/remote_clip_audio_test.dart` — a clip's gain, pan, fade in, fade out and noise reduction through `timeline.clip.update`: the content is sent under its variant key with the answer's `type` tag removed, the settings under their `kind`, every untouched visual field (crop, transform, opacity, effects, transitions) byte-identical to what the host reported, and an EQ/compressor/curve write refused as `WEB_CLIP_AUDIO_STAGE_NOT_RESTATED` with nothing sent. **Proven red** twice: `Expected: ['media'] / Actual: ['media_id', 'source_range', 'type']`, and an emptied stage guard letting the refused write through | unit |
| AC85 | `apps/or_app/test/remote_write_actions_test.dart::a time goes on the wire as a number JSON can carry` — every command's arguments pass through `_wire`, so a `ProjectRationalTime`'s `BigInt` numerator reaches the encoder as an `int`; the lane encodes the recorded body exactly as `WebSurfaceTransport.post` does. **Proven red** by removing `_wire`: `threw JsonUnsupportedObjectError: Converting object to an encodable object failed: Instance of '_BigIntImpl'` | unit |
| AC86 | `apps/or_app/test/remote_clip_audio_test.dart::a playback rate writes the length the engine will check` — `timeline.clip.update` carrying the new `playback_rate` under the content's `media` key and a `timeline_duration` computed in exact integers and reduced (`1/2` at `2/1` is `1/4`, measured against the CLI), because the engine refuses a clip whose length and rate disagree; a rate of `0/1` is refused as `WEB_CLIP_RATE_INVALID` with nothing sent. **Proven red** by sending the source span as the length: `Expected: {'numerator': 1, 'denominator': 4} / Actual: {'numerator': 1, 'denominator': 2}` | unit |
| AC87 | `apps/or_app/test/remote_preview_transport_test.dart::a meter reset is its own route and answers the state shape` — `POST /api/preview/meters` reaches the host's `preview_reset_meters` and answers the state route's body, because a page cannot measure samples it never receives; a runtime without meters is `WEB_METERS_UNSUPPORTED` while a host with no runtime is `WEB_PREVIEW_ABSENT`. `::a seek is a body JSON can encode` — every transport body walks `_wire`, proven by encoding the recorded body, because a `ProjectRationalTime` carries a `BigInt` that `dart:convert` refuses. **Proven red** by sending the body unwired: `Expected: return normally / Actual: <Closure: () => String> / Which: threw JsonUnsupportedObjectError:<Converting object to an encodable object failed: Instance of '_BigIntImpl'>` | unit, integration |
| AC88 | `apps/or_app/test/remote_loudness_test.dart` — `GET /api/preview/loudness?target=broadcast|streaming` answers the engine's own distance, gain and summary sentence (`or_core::correction_for`/`correction_summary`) measured by the host's runtime against the project's own master range, because a page receives frames and not samples; `{"correction": null}` means nothing has been measured, `WEB_INVALID_TARGET` (400) refuses a target `or_core::LoudnessTarget::parse` does not take, and `ProjectLoudnessTarget.wireName` carries the two spellings the engine parses. **Proven red** by deleting the override: `Unsupported operation: Symbol("previewLoudnessCorrection") is not routed to the host yet` | unit, integration |
| AC89 | `apps/or_app/test/core_gateway_web_test.dart` + `crates/or_web/tests/server.rs::the_catalogue_answers_the_page_with_the_entries_the_window_reads` — `GET /api/assets?query=&kind=&commercial_only=` answers the entries `or_core::search_assets` answers (sixteen fields, the twelve the page's `AssetEntry` keeps asserted), an unknown kind filters nothing, and `CoreGateway.searchAssets` is the single door both the window (`rust.search_asset_library`) and the page (the route) go through, because a direct `rust.` call is one the page cannot make. **Proven red** by deleting the override: `Unsupported operation: Symbol("searchAssets") reads this machine, and the surface does not publish it yet` | unit, integration |
| AC90 | `apps/or_app/test/remote_credits_test.dart` + `crates/or_core/src/asset_catalog.rs` `credit_line_tests` — `GET /api/credits` answers the lines `or_core::credit_lines` builds from the project's media (deduplicated, in the media's order, an id the catalogue does not hold skipped, empty when nothing is owed), because a page that rebuilt the sentences would be a second statement of a legal fact; an answer in an unknown shape is `WEB_CREDITS_UNREADABLE` and is not read as "owes nothing". **Proven red** by deleting the override: `Unsupported operation: Symbol("projectAssetCredits") is not routed to the host yet` | unit, integration |
| AC91 | `apps/or_app/test/remote_clip_flags_test.dart` — `setTimelineClipReversed` and `setTimelineClipFrozen` restate the clip the project holds through `timeline.clip.update` with one key changed inside `content.media`, leaving the source range, the media id, the host's `timeline_duration` and the clip's settings untouched, because the answer omits both keys when they are false and a rebuilt settings map would reset a clip's audio; a clip whose content is not media is `WEB_CLIP_FLAG_NEEDS_MEDIA` with nothing sent. **Proven red** by deleting both overrides: `Unsupported operation: Symbol("setTimelineClipReversed") is not routed to the host yet` | unit |
| AC92 | `apps/or_app/test/remote_clip_verbs_test.dart` — `duckTimelineClip` sends `timeline.clip.duck` with `duck_millidecibels` (the window's own `duckDecibels * 1000`, because the command takes millidecibels and a duck that arrived as decibels would be a thousand times too deep) and `rippleDeleteTimelineClip` sends `timeline.clip.ripple_delete` with `{\"clip_id\"}` alone, because the engine moves the clips after the deleted one and a page that sent new positions would compute a layout the engine owns; both carry the revision the host last answered (7 then 8). **Proven red** by deleting both overrides: `Unsupported operation: Symbol(\"duckTimelineClip\") is not routed to the host yet` | unit |
| AC93 | `apps/or_app/test/remote_clip_verbs_test.dart` — `slipTimelineClip`, `rollTimelineClip` and `slideTimelineClip` each send `{"clip_id", "delta": {"numerator", "denominator"}}` to `timeline.clip.slip`/`.roll`/`.slide` from one implementation, and send no clamping of their own because the engine clamps to what the clip holds and what its neighbours allow. **Proven red** by deleting the overrides: `Unsupported operation: Symbol("slipTimelineClip") is not routed to the host yet` | unit |
| AC94 | `apps/or_app/test/remote_sequence_verbs_test.dart` — `renameTimelineSequence` sends `timeline.sequences.rename` with `{sequence_id, name}`, `removeTimelineSequence` and `removeMedia` send `timeline.sequences.remove` and `media.remove` with the id alone, and a refusal (HTTP 409 `{code, message}` from `crates/or_web/src/server.rs:530`, turned into `ProjectGatewayException` by `WebSurfaceTransport._send`) reaches the caller instead of becoming an action result, because the page does not hold the set of clips that draw a sequence. **Proven red** by deleting the overrides: `Unsupported operation: Symbol("removeTimelineSequence") is not routed to the host yet` | unit |
| AC95 | `apps/or_app/test/remote_sequence_clips_test.dart` — the eight sequence clip verbs send `timeline.sequences.command` with `{"sequence_id", "command": {"command_id", "arguments"}}` and the inner command's `schema_version`, because the sequence is named outside the inner command (`crates/or_app_bridge/src/api/timeline.rs:2973`) and a page that sent the inner id would edit the root timeline with the same arguments; a ripple that is off travels as an absent key and a split's `new_clip_id` is a v4 id the page made. **Proven red** by deleting the overrides: `Unsupported operation: Symbol("moveSequenceClip") is not routed to the host yet` | unit |
| AC96 | `apps/or_app/test/remote_sequence_clips_test.dart` — `addSequenceTrack` (a v4 `track_id` made by the page plus the kind's wire name, because an FRB call cannot answer with an id and a page can), `removeSequenceTrack` (`{track_id}`) and `moveSequenceTrack` (`{track_id, to_index}`, the engine renumbering the rest) each walk through `timeline.sequences.command`. **Proven red** by deleting the three overrides: `Unsupported operation: Symbol("addSequenceTrack") is not routed to the host yet` | unit |
| AC97 | `apps/or_app/test/remote_sequence_clips_test.dart` — `addSequenceMarker` (a v4 `marker_id` the page makes, `label`, `timeline_time`), `moveSequenceMarker`, `renameSequenceMarker` and `deleteSequenceMarker` walk through `timeline.sequences.command` with the four distinct argument maps, because the bridge's `MarkerId::generate()` cannot answer an FRB call with an id and a page that never learned the id could not move or rename the marker it made. **Proven red** by deleting the four overrides: `Unsupported operation: Symbol("addSequenceMarker") is not routed to the host yet` | unit |
| AC98 | `apps/or_app/test/remote_export_status_test.dart` — `exportStatus` and `cancelExport` post `{"kind": "export", "request": {"operation": "status"|"cancel", "request": {project_id, project_instance_id, job_id}}}` (the types' own serde tags, `crates/or_core/src/application/types.rs:3303` and `crates/or_core/src/application/mod.rs:312`) to `/api/export/status`/`/api/export/cancel`, decode `{succeeded, error_code, message, job}`, and treat a refusal with no `job` as its own code and sentence rather than as a job that started. **Proven red** by deleting the overrides: `Unsupported operation: Symbol("exportStatus") is not routed to the host yet` | unit |
| AC99 | `apps/or_app/test/remote_export_status_test.dart` + `crates/or_web/tests/server.rs::a_size_bound_answers_the_engine_s_number_and_its_null` — `exportSizeBound` reads `GET /api/export/size-bound` and answers `or_core::export_size_bound`'s own number, `null` for a shape that cannot be bounded (`frames == 0`, `crates/or_core/src/hardware.rs:207`) rather than zero bytes, and `400 WEB_INVALID_PROFILE` for a profile name nobody publishes, because the alias table lives once in `or_core::ExportProfile::parse`/`ExportQuality::parse` and both the bridge and the route delegate to it. **Proven red** by deleting the override: `Unsupported operation: Symbol("exportSizeBound") is not routed to the host yet` | unit, integration |
| AC100 | `apps/or_app/test/remote_snap_test.dart` + `apps/or_app/test/remote_sequence_clips_test.dart` — `resolveTimelineSnap` queries `timeline.snap` (schema 2) with `{operation, clip_id, target_track_id?, target_time}`, omits the track key entirely when there is no target track, and decodes `moving_anchor`/`target_kind` into the app's enums so a person reads which edge a clip is about to align with; `moveSequenceClips` sends one `timeline.clips.move` for the whole group so a refusal cannot leave a half-moved selection. **Proven red** by deleting the overrides: `Unsupported operation: Symbol("resolveTimelineSnap") is not routed to the host yet` | unit |
| AC101 | `apps/or_app/test/remote_sequences_test.dart` — `listProjectSequences` reads `project.sequences` and keeps the counts beside the names with both shape fields optional (`crates/or_core/src/application/types.rs:2828`), and `createTimelineSequence` sends `timeline.sequences.create` with a v4 `sequence_id` the page made plus `{name, frame_rate, canvas}`, refusing a half-stated shape (`WEB_SEQUENCE_SHAPE_INVALID`) before it travels because the other half would be a number nobody typed. **Proven red** by deleting the overrides: `Unsupported operation: Symbol("listProjectSequences") is not routed to the host yet` | unit |
| AC102 | `apps/or_app/test/remote_sequences_test.dart` — `setSequenceOutput` writes canvas, then frame rate, then shutter as three `timeline.sequences.command` wrappers, stopping at the first refusal like `crates/or_app_bridge/src/api/timeline.rs:2020`, lets each write carry the revision the previous answer reported (7 → 8 → 9), sends nothing when nothing was asked for, and refuses half of a canvas or a rate (`WEB_SEQUENCE_SHAPE_INVALID`) before anything travels. **Proven red** by deleting the override: `Unsupported operation: Symbol("setSequenceOutput") is not routed to the host yet` | unit |
| AC103 | `apps/or_app/test/remote_insert_clip_test.dart` — `insertTimelineClip` sends `timeline.clip.insert` with a page-made v4 `clip_id`, `source_range` as `{start, duration}` (measured: a span longer than the file answers `a clip cannot use more of its source than the source has`), and omits `mode`/`overwrite_split_clip_id` when the caller stated neither, so the engine's own `insert` default is what applies. **Proven red** by deleting the override: `Unsupported operation: Symbol("insertTimelineClip") is not routed to the host yet` | unit |
| AC104 | `apps/or_app/test/remote_text_clip_test.dart` + `crates/or_core/src/timeline.rs::a_clip_write_speaks_the_tagged_shapes_this_type_serialises` — a clip write speaks the types' own tagged shapes (`content` internally tagged with `type`, `settings` adjacently tagged `kind`/`value`; the externally tagged forms are refused), `updateTimelineTextClip` restates the stored clip and replaces only `content.text`/`content.formatting`, and a clip the host does not hold as text is refused by name (`WEB_TEXT_KIND_MISMATCH`) before anything travels | unit |
| AC105 | `apps/or_app/test/remote_sequence_restate_test.dart` — `updateSequenceTextClip` and `setSequenceTrackState` read the clip/track out of `project.sequence.timeline` (schema 1) before restating, replace only what was edited, send stored `settings` back untouched, keep a value the caller did not touch, and refuse a clip or track the sequence does not hold (`TIMELINE_CLIP_NOT_FOUND`/`TIMELINE_TRACK_NOT_FOUND`) before anything travels. **Proven red** by deleting the overrides: `Unsupported operation: Symbol("updateSequenceTextClip") is not routed to the host yet` | unit |
| AC106 | `apps/or_app/test/remote_sequence_timeline_test.dart` — `sequenceTimeline` decodes `project.sequence.timeline` (schema 1) whole: rate, canvas, shutter, markers, tracks with their full `TrackState` (a −600 mB fader arrives), and clips whose `mediaName`/`hasAudio` come from the media page and whose `sequenceName` comes from `project.sequences` only when a compound clip exists; an omitted `playback_rate`/`reversed`/`frozen` is the default, an omitted formatting field is `TextFormatting::DEFAULT`, a caption defaults to the bottom anchor, and `animated` is read from the keyframes. **Proven red** by deleting the override: `Unsupported operation: Symbol("sequenceTimeline") is not routed to the host yet` | unit |
| AC107 | `apps/or_app/test/remote_clip_animation_test.dart` — `getTimelineClipAnimation` decodes the eleven `settings.value.animation.<channel>.keyframes` channels (an untouched channel is an empty list, measured) and `updateTimelineClipAnimation` swaps the animation inside the settings it read, writes all eleven channels, and keeps the rest of the settings and the content as they were; a clip whose settings are the audio half is refused by name (`WEB_CLIP_NEEDS_VISUAL`). **Proven red** by deleting the overrides: `Unsupported operation: Symbol("getTimelineClipAnimation") is not routed to the host yet` | unit |
| AC108 | `apps/or_app/test/remote_web_surface_test.dart` — on the page the Remote (web) row describes the document's own origin (`webSurfaceOriginOf(Uri.base)`: `http://127.0.0.1:8737/#/apps` → host `127.0.0.1`, port `8737`, address `http://127.0.0.1:8737`; `https` defaults to 443, `http` to 80), a document that did not arrive over HTTP reports the stopped state, and `startWebSurface`/`stopWebSurface` are refused by name (`WEB_SURFACE_IS_THIS_PAGE`) because a page cannot bind or release the socket it is served from. **Proven red** by deleting the three overrides: `Unsupported operation: Symbol("webSurfaceState") is not routed to the host yet` | unit |
| AC109 | `crates/or_web/tests/server.rs::closing_a_dirty_project_is_refused_until_the_caller_permits_the_loss` + `apps/or_app/test/remote_close_test.dart` — `POST /api/close` (defaults both flags false) ends the session through `SharedProjectHost::close_shared` (dirty → 409 `WEB_UNSAVED_CHANGES`, permitted → 200 `{"closed":true}`, second close → 409 `WEB_SESSION_CLOSING`, `/api/save` afterwards → 503), and the page's `close` sends the flags it was given and throws on a refusal instead of pretending the project closed. **Proven red** by deleting the override: `Unsupported operation: Symbol("close") is not routed to the host yet` | integration + unit |
| AC78 | `apps/or_app/test/uuid_v4_test.dart` — 200 generated ids match `^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$`, a fixed byte source formats as `00010203-0405-4607-8809-0a0b0c0d0e0f` (so the version and variant nibbles are the only bits changed), and 1000 calls are 1000 distinct ids; `apps/or_app/test/remote_write_actions_test.dart::a split carries a fresh version 4 clip id for the second half` pins the same pattern where it is used, plus the three-key argument set `{clip_id, new_clip_id, timeline_time}` | unit |
| AC77 | `apps/or_app/test/remote_write_actions_test.dart::a delete names the clip and nothing else` (exactly `{clip_id}`) and `::a trim says which edge, when, and only ripples when asked` — `"edge": "end"` because `TimelineTrimEdge` is `rename_all = "lowercase"`, an exact `{numerator, denominator}` time, and NO `ripple` key unless the gesture asked for one (then `"edge": "start"` with `"ripple": true`), because the core's `ripple` is `#[serde(default)]` and always-sending it is the same edit spelled two ways | unit |
| AC76 | `apps/or_app/test/remote_write_actions_test.dart::a clip move is the window\'s own command, with an exact time` and `::a group drag is one command with a delta, not one per clip`; `crates/or_web/tests/server.rs::every_command_id_the_browser_gateway_sends_is_one_the_core_publishes` scans `apps/or_app/lib/project/remote_project_gateway.dart` for every `_actionFromCommand('…')` id and requires it in `or_core::command_catalog()`, with a floor of five so a broken scan cannot pass — **proven red** by renaming `TIMELINE_CLIPS_MOVE_ID` to `timeline.clips.shift`: `the browser gateway sends 'timeline.clips.move', which the core does not publish` | unit + source scan |
| AC75 | `apps/or_app/test/browser_canary_test.dart` (`@TestOn('browser')`, one assertion) plus `scripts/run_browser_lanes.sh --canary` (exit 78 for a host-level gap, 1 for a real failure) and `scripts/local_gate.sh`'s canary branch (78 → `skipped+=(flutter-browser)` and `status: partial`; any other non-zero → `status: failed`). **Measured** on the Windows host at `3463c075` and `cd9b9ca0`: `File modified during build. Build must be rerun.` then `Connection closed before test suite loaded.` on the canary itself — so that host reports the lane as skipped, while Debian and macOS run all five browser files | script + gate |
| AC74 | `crates/or_web/tests/server.rs::a_transport_action_reaches_the_relay_and_answers_where_it_now_stands` (play, seek and step reach the handler in order; the answer is the state route's own shape and names the runtime's 5/1 rather than the requested 7/2) and `::a_transport_request_that_names_nothing_is_refused_by_name` (400 `WEB_INVALID_TRANSPORT` / `WEB_INVALID_TIME` / `WEB_INVALID_SPEED`; 409 with the handler's own code when it refuses); `apps/or_app/test/remote_preview_transport_test.dart` — three lanes: every verb is one POST to `/api/preview/transport` with the arguments the window would send (a previous-frame step is `{"forward": false}`), the answer is parsed from the host's position, and a refused speed keeps `INVALID_PREVIEW_SPEED` instead of becoming `WEB_PREVIEW_UNREADABLE`. `apps/or_app/test/the_shell_reaches_the_host_test.dart` presses `Space` on the page and asserts the transport was driven with only the window's own verbs — **proven red** by deleting the five overrides: `Expected: non-empty / Actual: []` | unit + widget |
| AC73 | `apps/or_app/test/remote_write_actions_test.dart` — four lanes over the command envelope the page sends: a rename is one `project.rename` at the handshake's revision with `{"name": …}` and answers the revision the command produced; undo and redo are `history.undo`/`history.redo` with `{}`, the second written against the first one's revision (`[7, 8]`); a refusal throws with the host's code (`PROJECT_CHANGED`, `the project moved on`) instead of a failed `ProjectActionResult` carrying the engine's words; and the envelope carries the ids the handshake read with no `null` in it. `apps/or_app/test/the_shell_reaches_the_host_test.dart` presses `Ctrl+Z` on the page and asserts the host received exactly `['history.undo']` — **proven red** by deleting the `undo` override: `Expected: ['history.undo'] / Actual: []` | unit + widget |
| AC72 | `apps/or_app/test/editor_settings_test.dart::the browser surface is on until a person turns it off` — a settings file that predates the keys (`{"version": 5, "simple_mode": true}`) loads with `remoteWebAutoStart` true and port 8737, and turning it off with port 9050 survives a second store reading the same directory, because the switch is a preference and not runtime state. `WebSurfacePanel` reports every successful toggle through `onPreferenceChanged` and `app_shell` reads the preference in `_serveRemoteWebIfPreferred` when a project opens, refusing silently so a taken port cannot stop a project from opening (the Settings row reports the state the core answers) | widget |
| AC70 | `scripts/ui_scenarios/assistant-panel-text-300.json` (23 steps at `text_scale: 3.0`) plus `apps/or_app/test/assistant_panel_scale_test.dart` (no overflow at 320x440 and 3.0, and the composer is less than half the panel — so a composer that grew to the whole rail fails even though it fits). **Proven red** by restoring the panel from HEAD: `A RenderFlex overflowed by 89 pixels on the bottom` at `assistant_panel.dart:133` | journey + widget |
| AC69 | `scripts/ui_scenarios/editor-wide-text-300.json` (a 1440x900 project at `text_scale: 3.0`) plus `apps/or_app/test/wide_chrome_scale_test.dart` (no overflow at 3.0, and `workspace-project-name` still drawn so a fix that hid the title fails). **Proven red** by restoring both files from HEAD: `34`, `8.6`, `7.4 px` twice each | journey + widget |
| AC68 | `scripts/ui_scenarios/compact-300.json` (the compact editor journey at 320x440 and `text_scale: 3.0`), `apps/or_app/test/compact_navigation_scale_test.dart` (no overflow at 3.0, every destination ≥44 px and ≥60 px, and 61 px at 1.0 so the floor never tightens), and `apps/or_app/test/inspector_scale_test.dart` (the whole inspector scrolled at both 2.0 and 3.0 — the 3.0 run found the `COLOUR WHEELS` header 15 px past its row). **Proven red** one shape at a time: `… 4 exceptions … overflowed by 11 pixels` from the bar, then `… overflowed by 43 pixels` from the media panel | journey + widget |
| AC67 | `apps/or_app/test/one_sentence_test.dart` — the stopped-harness sentence at exit zero and at a positive and negative code, the render fallback with no view, and a view message still winning over it. **Proven red** by changing the shared wording: `Expected: 'The harness stopped.' / Actual: 'The harness stopped unexpectedly.'` | widget |
| AC66 | `apps/or_app/test/project_file_access_reason_test.dart` — the constant's exact wording, then a read of the two screens that fails when either spells the sentence itself or does not name the shared constant. **Proven red** by restoring the copy in `projects_screen.dart`: `Actual: <true>` | source scan |
| AC65 | `apps/or_app/test/assistant_harness_url_test.dart` — every harness kind answers an https address with a host, the three explicit harnesses are distinct, and `auto`/`custom`/`dsh` all answer `defaultAssistantInstallUrl`, which is the value both resource panels default to. **Proven red** by changing the constant alone: `Expected: '…/deepseek-harness-drifted' / Actual: '…/deepseek-harness'` | widget |
| AC64 | `apps/or_app/test/color_contrast_test.dart` — every text token against the six fills; the ratio formula anchored to white-on-black 21:1 and a colour against itself 1:1; and `motionSceneSwatches` asserted to be a palette (non-empty under 6:1, and not containing a text token). **Proven red** against the old palette: `textMuted on surfaceHover is 4.45:1`, `textMuted on surfaceSelected is 4.26:1`, `danger on surfaceSelected is 4.48:1` | widget |
| AC63 | `apps/or_app/test/creative_direction_store_test.dart::a save is one step, so a reader never sees half a file` — a reader looping over `load()` while twelve saves of four hundred directions run must never answer the empty list, and a reload afterwards must hold all four hundred; `::two stores saving at once both survive` presses the same property through two stores on one file. **Proven red** against the in-place write: `Expected: empty / Actual: [1, 2, 3, 4, 6, 7, 8, 9]` with `a read landed on a half-written file` | widget |
| AC39 | `apps/or_app/test/content_credits_test.dart` — six lanes over the panel built from a real nine-entry catalogue: the sound row's licence reads `MIT` with `credit it: Sound generated by Opencut Reinforced.` and `7 entries produced by this build`; `No attribution is required` is gone; a `CC BY-NC 4.0` LUT states `paid videos not allowed` rather than being averaged with the MIT rows; a kind with no entries draws no row; a build with no catalogue draws `library-credit-catalogue-unavailable` and states no licence for sounds while still stating the fonts'; a failed read draws `library-credit-catalogue-failure`. **Proven red** by restoring the hand-written sound row: `Expected: 'MIT' / Actual: 'Generated on this device'` and `Found 1 widget with text containing No attribution is`. `apps/or_app/test/library_screen_test.dart::the bundled sounds are credited from the catalogue it ships` presses the same claim through the whole Library screen, and `scripts/ui_scenarios/library-tour.json` (43 steps) asserts it in the running app — the old panel fails it at `step 34 (expect_absent) still_present: {'text': 'Anything, including commercial video. No attribution is required because no third party owns the samples.'}` | widget + journey |

| AC32 | `apps/or_app/test/busy_guard_test.dart::every guard that refuses while an action runs says why` — reads `lib/shell/app_shell.dart`, walks each `_busy` guard's own block BY INDENTATION (a fixed window found `_showUnavailable(` further down the function for a guard whose block was empty, and the first version never treated the one-line `if (… || _busy) return;` form as a candidate at all), and fails on a guard that answers nothing. Plus `the sentence the guards answer with is one sentence`. **Proven red** by restoring `_relinkMedia`'s one-line guard: `Actual: [ 'lib/shell/app_shell.dart:8205: if (session == null || _activeProject == null || _busy) return;' ]`. Pressed by hand as well: `closing a project mid-action says why nothing happened`, `New Project says why it did nothing while an action runs`, `Open Project says why it did nothing while an action runs` | widget |
| AC32 | `apps/or_app/test/widget_test.dart::closing a project mid-action says why nothing happened` plus one lane per door (`New Project …`, `Open Project …`) — a save held open with `gateway.nextSaveCompleter`, then the door pressed; the sentence must be on screen, no dialog and no picker may open, and `closeCalls` must stay 0. One lane per door because a shared lane would pass on the other door's message. **Proven red** door by door: restoring `if (_busy) return;` in `apps/or_app/lib/shell/app_shell.dart:2741` fails only the New Project lane, `:3701` only the Open Project lane, `:9096` only the close lane — each `Expected: exactly one matching candidate / Actual: _TextWidgetFinder:<Found 0 widgets with text "Another project action is still running.` | widget |
| AC38 | `apps/or_app/test/mount_drift_test.dart` — two lanes: the scan finds more than 50 callback-taking classes (a reader that broke would pass for ever), no unrecorded class drifts, every record still matches the exact omitted set, and every record still describes a difference that exists. **Proven red** by deleting the §71 argument: `_EditorToolPanel is mounted with a different set of callbacks than the one recorded as deliberate: recorded: omits [onClose] / observed: … omits [… onEnsureTrack …]` | widget (source scan) |
| AC37 | `apps/or_app/test/widget_test.dart::the compact media insert creates the track it needs too` — 800x900, one media item, the dock's Media tool, the row's add action on a project with no tracks; `addTimelineTrackCalls` must reach 1, the sentence must be absent, and `Insert Clip` must be on screen. **Proven red** by removing the argument: `Expected: <1> / Actual: <0>`. `scripts/ui_scenarios/compact-auto-track.json` (23 steps at 800x900) fails at step 12 with `not_found: {'text': 'Insert Clip'}` and lands `V1, 1 clip` with it | widget + journey |
| AC35 | `apps/or_app/test/widget_test.dart::the compact drill-in offers the same three doors as the rail` — 800x900 (under the editor's own 980 px breakpoint), a compound clip on the timeline, the drill-in reached the way a person reaches it on a phone (the clip's menu, then the dock's Inspector, whose sheet replaces the inspector while a sequence is open); the panel, `sequence-contents-remove` and `sequence-insert-title` must all be drawn, `sequence-insert-caption` must NOT be (the sequence holds a text track, not a caption one), and the removal's own question must still be answerable with Keep. **Proven red** by removing the three callbacks from that mount: `Expected: exactly one matching candidate / Actual: _KeyWidgetFinder:<Found 0 widgets with key [<'sequence-contents-remove'>]: []>`. `scripts/ui_scenarios/compact-sequence-drill-in.json` drives the same shape through the real app at 800x900 — before the fix it failed `step 23 (expect) not_found: {'key': 'sequence-contents-remove'}` and the drill-in's header drew four buttons where the rail drew five; after it, the header draws five (the remove door added), the engine's `TIMELINE_SEQUENCE_IN_USE` refusal leaves the panel and its name on screen (`wait_key sequence-contents-panel` after `sequence-remove-accept`), and adding a text track makes `sequence-insert-title` appear. The refusal's SENTENCE is asserted by `::a refused sequence removal says why and keeps the panel` rather than by the journey: it arrives as a snackbar on the overlay above the sheet's route, and a semantics tree read from inside that route cannot see it | widget + journey |
| AC34 | `scripts/ui_scenarios/compact-large-text.json` — 390x844 at `text_scale: 2.0`: the new-project dialog reaches its confirm button, the dock is drawn (`mobile-editor-tool-dock`), the empty state scrolls to `timeline-empty-add-video` and a track is added (`V1`). Covers the `scrollable: true` + `OrDialogSizes.width` fix on `_ProjectNameDialog` and `_MobileToolDock._heightFor`. **Proven red both ways**: with only the dialog reverted, `step 3 (tap) exception: {'key': 'confirm-new-project'} - Multiple exceptions (8) …`; with only the dock reverted, the same step dies on 16× `A RenderFlex overflowed by 3.0 pixels on the bottom` at `editor_shell_preview_screen.dart:4882:32` | journey (harness) |
| AC33 | `apps/or_app/test/widget_test.dart::a refused canvas says why in words, not in engine prose` — the fake's `canvasAnswer` returns the exact shape `set_timeline_sequence_canvas` answers (`succeeded: false`, `INVALID_SEQUENCE_CANVAS`, the engine's fragment); the canvas menu is driven and the banner must hold "both sides are needed" and not "4:1 ratio". **Proven red** by restoring the old switch: `Actual: 'choose an even canvas size between 16 and 7680 within a 4:1 ratio'` | widget |
| AC31 | `apps/or_app/test/widget_test.dart::a sequence the project refused says which refusal it was` — a fake whose `createTimelineSequence` answers `TIMELINE_SEQUENCE_LIMIT_EXCEEDED`, the picker's empty state driven to completion; the sentence about the sequence limit must be on screen and the old guess ("The name may be in use") must not. **Proven red** by restoring the guess: `Expected: exactly one matching candidate / Actual: _TextContainingWidgetFinder:<Found 0 widgets with text containing holds as many sequences as it can>` | widget |
| AC30 | `apps/or_app/test/motion_library_test.dart::a refused render says why in words, not in a wire code` — the fake answers `succeeded: false, code: 'MOTION_INVALID_JSON', message: 'MOTION_INVALID_JSON'` (the shape the bridge sends) and the notice must hold "not JSON this build understands" and not the code; `apps/or_app/test/motion_render_failure_test.dart` holds the other halves (a code the table does not know keeps its own words, a refusal that never reached the bridge uses the fallback). **Proven red** by restoring `final message = view?.message ?? '';` | widget |
| AC29 | `apps/or_app/test/bridge_error_guard_test.dart::every gateway method converts the bridge error a call can raise` — reads `pub fn … -> Result<_, ProjectBridgeError>` out of every non-generated Rust file with test MODULES removed by brace matching, then fails on any gateway member that calls one without converting. Measured both ways on `listCompositions` left un-converted: the old `indexOf` reader reports `All tests passed!`, the brace-matched reader reports `these gateway methods can raise a bridge error a surface cannot read: listCompositions calls listCompositions` | unit (source scan) |
| AC28 | `apps/or_app/test/editor_inspector_clip_resolution_test.dart::a clip that resolves after its page only draws fresh audio` — mounts the panel at revision 5 with no clip, then remounts it at the SAME revision with the clip, and asserts the audio settings were read once and the `Reduce noise (dB)` field holds the re-read `0` rather than the `12` it was left with; `scripts/ui_scenarios/video-clip-audio.json` drives the same shape end to end (undo after setting 12 dB). **Proven red** by dropping the two clip conditions: `Expected: <1> / Actual: <0>` with the reason `the resolved clip is read once` | widget + journey |
| AC1, AC2 | `apps/or_app/test/library_screen_test.dart` (18), `widget_test.dart` | widget |
| AC27 | `apps/or_app/test/widget_test.dart::the whole failed preview tile is the retry target` (a `PREVIEW_UNAVAILABLE` preview draws *The preview request failed, so nothing came back. Retry to ask again.* as its semantics label, and tapping the tile corner still asks again); `apps/or_app/test/media_preview_kinds_test.dart::a failed preview says which reason it failed for` (each of the four codes, plus an unknown code and a null, mapped). **Proven red** by restoring `final failure = 'Preview unavailable. Retry.';`: `Expected: exactly one matching candidate / Actual: _ElementPredicateWidgetFinder:<Found 0 widgets with a semantics label named "The preview request failed …">` | widget |
| AC26 | `apps/or_app/test/widget_test.dart::a look the store would not remove says so and stays` — a `deletePreset` that records the name and answers `false`, a `loadPresets` that keeps returning the same look; asserts the store was asked once, the chip is still drawn, and `effect-preset-error` reads the sentence. **Proven red** by restoring the previous body: `Expected: exactly one matching candidate / Actual: _KeyWidgetFinder:<Found 0 widgets with key [<'effect-preset-error'>]: []>` | widget |
| AC25 | `apps/or_app/test/widget_test.dart::Enter does what the marker dialogs' buttons do` (the label field of Add Marker and the field of Rename Marker, each pressed with the platform's `TextInputAction.done`, then the gateway counters and the drawn label); `apps/or_app/test/motion_library_test.dart::Enter in the scene-name field saves the scene` (the dialog closes and the notice names the typed name). **Proven red three ways**: dropping either `onSubmitted` gives `Expected: <1> / Actual: <0>` on the matching gateway counter; restoring `field.dispose()` without the settle delay throws `A TextEditingController was used after being disposed`. A trap recorded here: `tester.sendKeyEvent(LogicalKeyboardKey.enter)` does NOT reach `onSubmitted` in a widget test — measured on a bare `TextField` (`SUBMITTED` never printed), so the lanes use `tester.testTextInput.receiveAction(TextInputAction.done)`, which is what the platform sends | widget |
| AC24 | `apps/or_app/test/command_palette_test.dart` (five: Enter runs the highlight and closes the palette; ArrowDown/ArrowUp move it and wrap; typing again puts it back on the first match; Enter on an empty list runs nothing and leaves the palette; Escape still closes). **Proven red three ways**: `onKeyEvent` returning `KeyEventResult.ignored` fails three lanes; `onChanged: (_) => setState(() {})` (no reset) fails "typing again …" with `Expected: ['save'] / Actual: ['split']`; the missing highlight drawing is what the first lane's finder reads | widget |
| AC23a | `apps/or_app/test/icon_button_name_test.dart::every glyph-only tap target carries a name` (brace-matches each `InkWell(`/`InkResponse(` whose arguments hold an `Icon(` and an `onTap:` and no `Text(`, then requires a `tooltip:`, a `Semantics(label: …)` or a `Tooltip(message: …)` enclosing it). **Proven red** by dropping the label from one: `Actual: ['lib/screens/transition_preview.dart:305']` | widget |
| AC23 | `apps/or_app/test/icon_button_name_test.dart::every icon-only control carries a name` — brace-matches every `IconButton(` in `apps/or_app/lib` (100 of them) and follows the `child:` chain to a `Tooltip(message: …)`. **Proven red twice**: removing `tooltip: 'Clear the search'` from `apps/or_app/lib/screens/effect_browser_panel.dart` reports `lib/screens/effect_browser_panel.dart:438`; dropping the wrapper reader reports the six controls `app_top_bar.dart` names from outside (`lib/shell/app_top_bar.dart:111, 372, 400, 412, 456` and `editor_timeline_panel.dart:1422`) | widget |
| AC3, AC4 | `apps/or_app/test/shortcut_sheet_test.dart`; `apps/or_app/test/library_catalog_test.dart::shortcut rows do not hard-code one desktop modifier` | widget |
| AC5 | `scripts/ui_scenarios/compact-sequence-drill-in.json` (800x900: the drill-in opened from the dock's Inspector must draw `sequence-contents-remove` and, once a text track exists, `sequence-insert-title`; fails at step 23 with `not_found: {'key': 'sequence-contents-remove'}` on the build whose sheet mount omitted the three callbacks); `scripts/ui_scenarios/compact-editor-transform.json` (320x440: a selected clip must have `viewer-transform-overlay`, and dragging `viewer-transform-handle-br` must leave it there; fails at step 18 without the mount's `selectedVisualSettings`/`onCommitTransform`); `scripts/ui_scenarios/compact-inspector-clip-actions.json` (320x440: `inspector-clip-frozen` and `inspector-clip-reversed` must exist; fails at step 21 without the mount's five setters); `apps/or_app/test/widget_test.dart::the dock describes a tool the sheet draws as a tool` (390x844: every tool the sheet draws must carry `byTooltip('Open $tool')`); `scripts/ui_scenarios/compact-editor-journey.json`; `scripts/ui_scenarios/compact-levels-scopes.json` and `scripts/ui_scenarios/compact-timeline-tools.json` (390x844: the + menu must carry `Add sequence clip…` and `Add marker at playhead`, and the blade button must arm; fails at step 9 with `not_found: {'text': 'Add sequence clip…'}` on the build whose compact mount omitted the four parameters) (320x440: the dock's Levels button must draw `meter-tracks`, the Scopes button `scopes-histogram`; fails at step 8 with `not_found: {'key': 'meter-tracks'}` on the build that answered both with a placeholder) | journey |
| R10c | `scripts/ui_scenarios/first-video-text-200.json` (the whole first-video journey at `text_scale: 2.0`; failed at step 13 with the overflow before the clamp, passes with zero framework errors after it) | journey |
| R10b | `apps/or_app/test/widget_test.dart::a narrow top bar still states whether the project is saved` and `::a narrow top bar still says what the export is doing` (both proven red by stashing `apps/or_app/lib/shell/app_top_bar.dart`); `scripts/ui_scenarios/first-video-1024.json` (the whole journey at 1024×700) | widget + journey |
| R10a | `apps/or_app/test/widget_test.dart::a shortcut still works when no node owns the keyboard` (unfocuses the tree, then `C` must still arm the blade tool); `scripts/ui_scenarios/blade-cut.json` | widget + journey |
| AC6 | `apps/or_app/test/platform_copy_test.dart`; menu tests | widget |
| AC7 | `apps/or_app/test/library_catalog_test.dart::every template has a unique id and a usable canvas`, `::every starter overlay resolves to a text preset`; `library_template_previews_test.dart` (3) | widget |
| AC8 | `apps/or_app/test/library_catalog_test.dart::{every effect carries a catalogue id this build renders, the tab and the renderer name the same seven sounds, the catalogue describes every sound this tab inserts}`; `apps/or_app/test/asset_bytes_write_test.dart` (five); `crates/or_audio/src/sfx.rs::{the_catalogue_records_the_bytes_this_renderer_produces, every_recorded_hash_is_reproduced_byte_for_byte, a_render_is_deterministic_so_the_hash_means_something, an_effect_is_audible_and_never_clips}`. **Proven red** by ignoring the catalogue's verdict in the app (`Expected: false / Actual: <true>`) and by breaking a recorded hash on either side | unit + widget |
| AC20 | `crates/or_app_bridge/src/api/project_media.rs::credit_tests::{a_receipt_this_project_wrote_and_an_edit_since_names_what_moved, a_receipt_from_another_project_is_not_agreement, a_receipt_opened_after_the_host_closed_claims_no_comparison}` (the three outcomes, each a separate assertion); `apps/or_app/test/widget_test.dart::the export dialog opens the receipt its own sentence promises` (the button exists, the destination asked about is the remembered delivery, the sheet draws the summary and the moved clip). **Proven red** by ignoring the project id in the comparison (`belongs_to_this_project = true` → "the ids disagree") and by never drawing the button (`Found 0 widgets with key [<'export-open-last-receipt'>]`), and gating it on the reusable sequence folder (`Found 0 widgets with key [<'export-open-last-receipt'>]` in "a project that only delivered a video can open its receipt"); `apps/or_app/test/delivery_memory_test.dart` (an encoded delivery sets the last delivery without replacing the reusable folder, a sequence sets both, a version 1 file reads its folders as last deliveries, and a written record says version 2) | unit + widget |
| AC19 | `apps/or_app/test/delivery_memory_test.dart` (a delivery is remembered per project; the last one replaces the earlier; a delivery from one store is visible to a NEW one, as a second launch has; a missing file means nothing remembered; a broken file costs the fast path and nothing else; one unreadable entry does not discard the others; two records in a row both land, proven red by saving a whole value instead of a change), `apps/or_app/test/widget_test.dart` "a delivery from a previous launch still offers its frames" (an injected store carrying the project's earlier folder; the note is drawn AND the path reaches `lastExportReuseFrom`, proven red by removing the `initState` load → `Found 0 widgets with key [<'export-reuse-note'>]`), "a remembered delivery whose folder is gone is not promised" (an address whose probe answers false draws no note, proven red by answering the promise from the address alone → `Found 1 widget with key [<'export-reuse-note'>]`), and `deliveryLooksReusable` itself (a folder with its plan beside it is reusable, a deleted folder is not, a folder with no plan is not); the neighbouring lane "the export dialog promises a reuse only when there is one" still holds the other direction, and while this work was landing it caught the promise being sent to a profile that cannot copy frames; "a finished file does not displace the sequence a project delivered" (an MP4 published over a remembered sequence folder leaves the folder in place, proven red by recording every destination → `Expected: '/tmp/mixed-frames' / Actual: '/tmp/mixed.mp4'`) | unit |
| AC18 | `crates/or_app_bridge/src/api/project_media.rs::credit_tests::{a_credit_list_names_each_asset_once_and_ignores_an_ordinary_file, a_collected_id_resolves_to_the_line_the_licence_states, a_project_of_ordinary_files_owes_no_credit}` (one id per asset in library order, an ordinary file contributing nothing, and the id resolving to the licence's own sentence); `apps/or_app/test/widget_test.dart::{the export dialog names the credits the video owes, a project of ordinary files draws no credits row}` (the row, its heading, each line, and an empty list drawing nothing). **Proven red** by dropping the duplicate check in `collect_asset_ids` (`left: ["or-sfx-tick", "or-sfx-tick"] / right: ["or-sfx-tick"]`) and by reading no credits in the export dialog (`Found 0 widgets with key [<'export-credits'>]`) | unit + widget |
| AC17 | `apps/or_app/test/speech_model_choice_test.dart` (four: a dropped id is null not a neighbour, the first row is used only when nothing is marked active, an empty catalogue has no answer, an installed model is found by id); `apps/or_app/test/widget_test.dart::removing the selected model says so instead of selecting a neighbour` (opens the audio tools, removes the installed model, and the fake catalogue's second answer has forgotten it). **Proven red** by restoring `orElse: () => catalog.first` in `speechModelById` (`Expected: null`) and by selecting the fallback with an empty error line (`Found 0 widgets with key [<'speech-model-error'>]`) | widget + unit |
| AC16 | `crates/or_cli/tests/commands.rs::{a_project_answers_the_credits_it_owes_without_a_command_line, a_move_keeps_the_credit_a_relink_does_not_restate}` (the real binary: plain media owes nothing, `--asset` makes `assets credits --project` answer without `--id`, an unknown id and a template are both refused with the project file unchanged, `--id` + `--project` exits 2, and a patched document does not open); `crates/or_core/src/project_document.rs::{a_media_item_records_the_catalogue_asset_it_came_from, a_media_item_refuses_a_catalogue_id_no_build_can_look_up, a_version_twelve_file_opens_and_rewrites_as_version_thirteen}`; `crates/or_core/src/application/tests/media.rs::{media_relink_keeps_the_catalogue_credit_a_new_path_does_not_mention, a_relink_that_states_an_asset_id_is_not_overruled_by_the_old_one}`; `apps/or_app/test/media_provenance_row_test.dart::{a catalogued file says where it came from and what it owes, a catalogued file with no credit owed says only that it is one, ordinary media offers no catalogue line}`. **Proven red three ways**: the v13 encoder writing `asset_id: None` (`left: Null / right: String("or-sfx-tick")`), `headless_media_add` ignoring the flag (`left: "no credits are owed" / right: "Sound generated by Opencut Reinforced."`), and the media row dropping the catalogue line | CLI + unit + widget |
| AC15 | `apps/or_app/test/asset_catalog_panel_test.dart::{a row names the file the catalogue vouches for, adding an entry says where its bytes went, a failed add is reported instead of nothing happening, a panel without an add action offers no button}`; `apps/or_app/integration_test/core_bridge_test.dart::a catalogue sound renders, lands on a timeline, and reopens`; `crates/or_cli/tests/commands.rs::a_generated_asset_renders_the_bytes_the_catalogue_records` (real `or assets verify`/`render`, and a refused template render leaving no file). **Proven red** by changing one byte of the tick's recorded digest: `or-sfx-tick renders 9d57e1a1…, the catalogue records ad57e1a1…` | widget + journey + CLI |
| AC9 | `apps/or_app/test/guided_steps_test.dart`; `scripts/ui_scenarios` guided journeys | widget + journey |
| AC10 | Settings resources tests; `scripts/check-repo.sh` staging rules | widget + gate |
| AC11 | `apps/or_app/test/editor_settings_test.dart::one store is the authority, so a later change keeps an earlier pin`, `::an update without a prior load reads the file first`; `apps/or_app/test/widget_test.dart::a guide toggle leaves the pinned encoder and the backend alone`; `apps/or_app/test/visual_settings_copy_test.dart::every copyWith states every field of its class` | widget |
| AC12 | `apps/or_app/test/narration_settings_test.dart::an update keeps what another store wrote in between` (two stores over one file: the second pins a voice, the first saves a region, both survive); `apps/or_app/test/widget_test.dart::a region change keeps a voice chosen after the screen opened` (**proven red** by restoring the stale-copy save: `Expected: 'Mai' / Actual: ''`) | widget |
| AC14 | `apps/or_app/test/widget_test.dart::{a guide switch keeps a preference the editor pinned, the performance panel keeps a preference the editor pinned}` (one store over one file: the editor pins an encoder after Settings has read, then a guide switch and a backend choice must each leave it). **Proven red twice**: the stale-copy save restored in `SettingsScreen._saveEditor` (`Expected: 'h264_vaapi' / Actual: <null>`) and the panel's own `settings.copyWith(…)` restored (`Expected: 'h264_vaapi' / Actual: <null>`) | widget |
| AC13 | `apps/or_app/test/assistant_workspace_test.dart::a settings change keeps a harness path pinned elsewhere` (the runtime panel's store pins a path, the controller then changes the workspace mode, both survive and the controller adopts the stored value). **Proven red** by restoring the cached-copy save: `Expected: '/opt/dsh/bin/dsh' / Actual: ''` | widget |
| R21 | `crates/or_app_bridge/src/api/asset_library.rs::tests` (eleven lanes), `apps/or_app/test/asset_catalog_panel_test.dart` (eleven). **Proven red four ways**: the search ignoring its arguments (three lanes), a thrown read drawn as an empty catalogue, the licence badge saying the same word either way, and `parse_kind` ignoring its argument (two lanes) | unit + widget |
| R24 | `crates/or_audio/src/sfx.rs` (seven lanes, including the cross-crate `the_catalogue_records_the_bytes_this_renderer_produces`), `crates/or_core/src/digest.rs` (two), `crates/or_core/src/asset_catalog.rs::a_recorded_digest_refuses_bytes_it_did_not_describe`, `crates/or_app_bridge/src/api/asset_library.rs::{a_generated_sound_renders_bytes_that_match_its_recorded_digest, every_sound_entry_renders_and_every_template_refuses}`, `apps/or_app/test/asset_bytes_write_test.dart` (five), `apps/or_app/test/library_catalog_test.dart::{the tab and the renderer name the same seven sounds, the catalogue describes every sound this tab inserts}`. **Proven red**: deleting the digest verdict from the app's plan (`Expected: false / Actual: <true>`) and the same seven hashes checked on macOS, Debian and Windows | unit + widget + three hosts |
| R25 | `crates/or_core/src/user_asset.rs` (twelve lanes: a file comes back with its bytes and its licence; an edited copy is reported changed not intact; an entry with no credit line answers `None` rather than a blank line; a file with no extension is refused by name; an empty file is refused rather than listed; a name is refused by the preset stores' own rule; re-adding a name replaces it and removes the file it used to own; delete says whether there was anything to delete; a full library refuses a new entry and still accepts a replacement; a file beyond the cap is refused before it is copied; two unreadable files do not hide the good entry beside them; the library is a different folder from the preset stores), `crates/or_app_bridge/src/api/user_asset.rs::{a_file_added_through_the_bridge_is_listed_with_its_state_and_its_credit, one_credit_line_shared_by_two_entries_is_printed_once, a_refusal_says_which_rule_it_broke_rather_than_succeeding_quietly, a_blank_licence_name_reads_as_reserved_rather_than_as_no_licence, a_deleted_entry_is_deleted_and_deleting_it_twice_is_an_answer, a_file_edited_behind_the_entry_is_reported_in_the_listing, adding_a_file_from_disk_copies_it_so_the_source_can_go_away}`, `crates/or_cli/tests/commands.rs::{a_file_a_person_adds_is_listed_credited_and_can_be_removed, a_library_copy_that_changed_is_reported_by_the_verify_verb, an_unknown_kind_is_refused_as_a_kind_rather_than_as_a_file_name}`, `apps/or_app/test/user_asset_panel_test.dart` (eight lanes), `apps/or_app/test/library_screen_test.dart` (the section exists when the library is readable, and is absent when it is not). **Proven red ten ways**: `verify` always answering intact (`left: Intact / right: Changed`), the replaced file left behind, both schema guards removed (`left: 2 / right: 1`), the empty-file guard removed, the byte read-back stubbed (`left: Some([]) / right: Some([82, 73, 70, 70, 100, 105, 115, 107])`), the size guard removed, the cap removed, the extension guard answered `bin`, the credit deduplication removed only after a lane was written for it (`left: ["Knock by Sam.", "Knock by Sam."]`), and the removal prose claiming a removal that did not happen. The unknown-kind message is its own proven-red case: the first version answered `ASSET_INVALID_FILE` — "that file's name has no usable extension" — for a person who typed `--kind hologram` | unit + cli + widget |
| AC21 | `apps/or_app/test/user_asset_panel_test.dart::{a file the person added is drawn with its licence and its state, a file that changed says so on its own row, an empty library says so rather than claiming a failure, adding a file asks for its facts and stores nothing on cancel, the facts a person states are the facts that are stored, removing a row asks the library and says what happened, the credits an entry owes can be read without leaving the panel, a library that cannot be read says so rather than looking empty}`, `apps/or_app/test/library_screen_test.dart::{the person's own library is its own section of the assets tab, a build that cannot read the person's library draws no section}`. **Proven red four ways** in the panel: the broken-state row gated off, the facts dialog bypassed with a fixed draft, a failed read answered as an empty list, and the section gate removed | widget |
| AC22 | `apps/or_app/test/user_asset_panel_test.dart::a name is taken from the file whatever separators the path has` runs three paths — `/tmp/library/knock.wav`, a backslash path and a forward-slash path under a Windows prefix — through the dialog and asserts each defaults the name field to `knock`. **Proven red** by restoring `path.split(Platform.pathSeparator).last`: `Expected: 'knock' / Actual: 'C:\\Users\\hp\\Music\\knock'` on Debian, and the same lane failed on Windows at `ab1c9291` with `Actual: '/tmp/knock'` before the fix | widget + three hosts |
| R23 | `crates/or_cli/tests/semantic_cli.rs::a_group_answers_to_the_folder_and_the_id_it_was_printed_with` adds a project through the display name, the folder and the id, then asserts an unknown name is refused WITH the list of groups that exist. **Proven red** by restoring the display-name-only match (`a group printed as "groups/geometry-series" must be usable as "groups/geometry-series"`) | CLI |
| R22 | `crates/or_runtime/src/lib.rs::{the_machine_budgets_are_one_allowance_not_many, explicit_budgets_are_independent_of_the_machine}`, `crates/or_app_bridge/src/preview.rs::export_gate_tests::two_runtimes_share_one_memory_allowance_instead_of_one_each`. **Proven red twice**: `machine_budgets` returning a fresh set each call (`left: 0 right: 1024`, "a second handle must see the bytes the first one charged") and the original inline-limits constructor restored in `PreviewRuntime::with_export_gate` ("the second project must see the memory the first one is holding") | unit |
| R20 | `apps/or_app/test/job_center_test.dart` (seven lanes), `apps/or_app/test/widget_test.dart::the job centre lists work from every project, not only the one in front`. **Proven red five ways**: rows drawing the kind instead of the project (`Found 0 widgets with text "Episode 01"`), a bar drawn for an unmeasured job, cancel iterating every flow (`Actual: <2>`), cancel using the project in front (`Actual: <0>`), and rows keyed by display name | widget |
| R19 | `apps/or_app/test/widget_test.dart::{a background export belongs to its own tab, not to the one in front, closing a background tab that is exporting is refused rather than silently dropping the file}`. **Proven red three ways**: one flow shared by the window (`Expected: no matching candidates / Actual: Found 1 widget with key [<'cancel-export'>]` — the editor offered to cancel somebody else's job), the tab activity marker never set (`Found 0 widgets with key [<'project-tab-activity'>]`), and the close refusal deleted (`Expected: <0> / Actual: <1>`) | widget |
| R18 | `crates/or_core/src/workspace_session.rs::{tab_group_tests, group_restore_tests}` (ten lanes), `crates/or_app_bridge/src/api/workspace_session.rs::group_bridge_tests` (four), `crates/or_cli/tests/commands.rs::{a_tab_group_can_be_made_joined_and_deleted_without_closing_anything, a_tab_group_refuses_a_duplicate_id_and_a_project_that_is_not_open}`, `apps/or_app/test/project_tab_groups_test.dart` (ten), `apps/or_app/test/project_tab_strip_test.dart` (+nine), `apps/or_app/test/session_restore_test.dart` (+four). **Proven red seven ways**: deleting a group closing its tabs (`left: 0 right: 2`), the dangling-group check deleted, a new group id minted on save, a collapsed group's heading not drawn, the assign control offered with no group, a control that can only add, and `--leave` still demanding `--id` | unit + cli + widget | The SHELL half: `apps/or_app/test/widget_test.dart::a tab group made in the strip survives a relaunch` makes a group from the strip and asserts the remembered row gained it (**proven red**: routing the five strip gestures through `_rememberTabRow` without the write reports `Expected: a value greater than <2> / Actual: <2> — grouping the open projects must write the row`). The PLAYHEAD half: `apps/or_app/test/widget_test.dart::a remembered tab carries the playhead the person left it at` opens a project, lets the preview report `7/3`, and asserts the remembered row records it (**proven red**: making the save write `null` reports `Expected: <Instance of 'ProjectRationalTime'> / Actual: <null> — the row must record where the playhead was, not where it started`). The VIEW half has three: `a remembered tab carries the zoom and scroll of its timeline` zooms twice and asserts the row records a zoom above a fit (**proven red**: a `_reportTimelineView` that returns early reports `Expected: a value greater than <1000> / Actual: <0>`); `a remembered frame lands at the zoom and scroll it recorded` restores a row with `zoomPerMille: 2000` and asserts the panel is at 2× (**proven red** before the restore existed: `Expected: a numeric value within <0.001> of <2.0> / Actual: <1.0>`); and `a timeline takes a scroll it is told to restore` asserts the offset reaches the scroller through the retry (**proven red**: `if (offset > 0 && false)` reports `Expected: a value greater than <0> / Actual: <0.0>`). The restore direction has its own lane, `a remembered playhead reaches the editor when the tab comes back`, which passed all along because its fixture wrote the row by hand — the write was the untested half.
| AC54 | `apps/or_app/test/timeline_labels_test.dart` — five lanes: numbering per kind in timeline order, the label follows the track beside it rather than its row, an empty timeline names nothing, every kind has one word, and a source scan fails when any file but `apps/or_app/lib/support/timeline_labels.dart` draws three or more kind arms. **Proven red** by restoring the meter panel's own loop: `Actual: ['lib/screens/editor_shell_preview_screen.dart']` | widget + source scan |
| AC55 | `apps/or_app/test/font_credits_test.dart` — every font row names a directory that exists, holds a `.ttf`, and carries as many weights as the row's badge claims, and that directory's licence file says `SIL Open Font License`. **Proven red** against the committed rows: `inter says "assets/fonts/inter", which is not a directory in this repository` | widget + tree scan |
| AC56 | `apps/or_app/test/file_name_test.dart` — five lanes: one name from a POSIX and a Windows path on any host, a trailing or doubled separator, `/` and `''` answering instead of throwing, the workspace wrapper agreeing, and a source scan for the three copied rules. **Proven red** by restoring `user_asset_panel.dart`'s copy: `Actual: ['lib/screens/user_asset_panel.dart']` | widget + source scan |
| AC57 | `cargo test -p or_app_bridge --lib` 363 passed plus the generator's own bookkeeping: regenerating after the deletion removed 83 lines from `crates/or_app_bridge/src/frb_generated.rs`, 67 from `packages/or_app_bridge/lib/src/rust/api/views.dart`, 106 from `frb_generated.dart` and 28 from `frb_generated.io.dart`, and no reference to the removed type survives except the comment recording why it went | bindings + `scripts/regenerate_bindings.sh` |

Recorded test gaps: no automated assertion that every palette entry opens a
surface (the check is a manual sweep plus the no-dead-control invariant); first-run
measurement paths are not exercised on a machine with a failing probe.

## Non-goals and rejected alternatives

- No plugin framework for features; a lightweight static descriptor is enough.
- No second navigation model for compact windows.
- Rejected: a per-screen snackbar, a modal first-run tour, a hard-coded shortcut
  table in the guide, a Library that writes project files directly.

## Open decisions

- **Palette coverage.** R2 forbids a dead entry, but no automated check walks every
  palette entry and asserts it opens a surface; today it is a manual sweep plus
  the no-dead-control widget tests. A descriptor-driven test that resolves every
  registered entry would answer it.
- **First-run failure path.** The host-facts path when a probe fails is not
  exercised on a machine where the probe can fail. A fake capability reporter
  injected into the first-run panel would answer it.
- **Compact-layout coverage.** The 980 px stacking rule has two journeys now —
  `compact-editor-journey.json` for the media sheet and
  `compact-levels-scopes.json` for the meter, the scopes and the composition
  list — and the sheet reuses `_EditorToolPanel`, so a tool needs a compact
  case only when its panel requires a width the sheet does not have.
