# Feature — Workspace and UI Shell

Last reviewed: 2026-12-05

Scope: the application shell, where controls live, and the interaction rules the
UI must keep. Visual language is in [design/design-language.md](../design/design-language.md);
non-regression invariants are in [design/ux-invariants.md](../design/ux-invariants.md).

## Shell slots

Stable regions: App Bar, Editor Tool Rail, Left Tool Panel, Viewer, Inspector,
Timeline Toolbar, Timeline, Task/Status Area, Command Palette, Dialog or Mobile
Sheet. New work integrates into an existing slot; a permanent new region needs
justification and review.

## Workspace destinations

Four project-independent destinations, in one rail on every desktop: **Home**,
**Projects**, **Library** and **Settings**; the editor replaces the workspace
once a project is open. Home is the first-run surface, Projects lists recent
work, Library is the creative catalogue, Settings owns machine configuration.

## First run

Home carries an explanation panel until the person either starts a project or
dismisses it: media stays where it is, a project is one `.orproj` file saved
atomically, and export runs locally with the hardware encoder when the machine
has one. The panel is three sentences and three actions (New Project, Open
Library, Read Guide) — no tour, no overlay, no modal. Dismissal is stored in
`welcome.json` beside the other preferences, and a preference file that cannot
be read shows the panel rather than hiding the only explanation a beginner gets.
The command palette is keyboard-first: typing narrows the list, the arrow keys
move a highlighted row, and Enter runs it. It did not use to — pressing Enter after
typing did nothing at all, because the search field has no `onSubmitted` and the
rows are reachable only by Tab (`?` on a bare host: `afterDownEnter open=1
ran=[]`). The palette now reads the arrows and Enter from an ancestor of the
field, draws the highlighted row in `OrColors.surfaceSelected`, and puts the
highlight back on the first match whenever the query changes, so a stale index
cannot point Enter at a command no longer on screen. `test/command_palette_test.dart`
holds all five behaviours and fails when the ancestor stops listening.

The command palette's **Show the Introduction** action brings the panel back
without restarting: a person who dismissed it without reading the machine facts
has no other route to them, and the panel is the only place the machine warning
appears.

The same panel also states what the machine is, measured once off the first
frame: the platform and build, processors, memory, free space on the volume that
will hold an export, and the export formats the linked encoder opens. Those two
lines come from `readHostFacts` and `describe_export_capability` — the same
measurements Settings shows — so the first sentence a beginner reads about
their computer is the one the editor will act on. When the disk is short of the
4 GB staging headroom the line becomes a warning that says why and what to do.
Until the measurement lands the lines are absent, never guessed.
A "Start from a template" row sits under the quick actions with the four
most-used shapes (landscape, vertical, square, tutorial) and an "All templates"
link into the Library. Picking one opens the same new-project dialog with the
name prefilled; the template supplies the canvas and frame rate, so the dialog
does not ask for a rate, and its overlays become ordinary text clips the person
can retype. A template never bundles media.

## Library

`AppDestination.library` is the project-independent catalogue, so a template or
a sound can be browsed before a project exists. Four tabs:

- **Templates** — canvas and frame rate per template, with starter text overlays
  placed through the ordinary `timeline.insertText` command after the create
  action releases the shell's busy flag. A template never asks for a frame rate;
  its own rate is applied and the create dialog's rate row disappears. A
  template that opens with a MotionScene shows the opening still of that
  composition above its summary (`library/template_previews.dart` renders it
  through the same `motionScenePreview` bridge call the Motion panel uses, once
  per template and cached for the session); a template without a scene or a
  still that fails to render keeps the text-only card.
- **Text** — seven text looks shown with their real font, size, weight,
  alignment and anchor, so the sample is the result rather than a promise.
- **Sound** — generated sound effects (tick, click, pop, whoosh, riser, impact,
  chime) written as real 16-bit PCM WAV into the app support folder, then
  imported through the ordinary media command; the music generator stays one
  action away.
- **Guide** — the in-app manual: start, import, edit, text, audio, export,
  shortcuts, files and troubleshooting. The `shortcuts` section draws the SAME
  rows the `?` sheet draws: `lib/library/shortcut_rows.dart` holds the list,
  `lib/shell/shortcut_sheet.dart` and `lib/screens/library_screen.dart` both read
  it, and `shortcutKeysForHost` spells `Ctrl/⌘` as `Cmd` on macOS and `Ctrl`
  elsewhere. The guide used to keep its own 24-row copy beside the sheet's 33;
  the two drifted, and the guide told a first-time user the bracket keys zoom
  while `[` and `]` seek five seconds (`GuideSection` has no `shortcuts` field
  any more, so a second table is a compile error). It ends with **Bundled content and licences**: the bundled catalogue
  read as licence rows — one per kind, with the licence, the attribution it
  obliges and whether paid videos are allowed, each DERIVED from the entries
  rather than written beside them (`library/asset_kinds.dart` holds the one list
  of kinds both this panel and the assets tab use) — and then the content the
  catalogue does not describe: the two bundled fonts, the per-project music
  generator and the motion library, which `library/content_credits.dart` states
  by hand with where each came from. The Text tab states the font licence beside the looks and the Sound
  tab states that the effects are synthesised rather than recorded.

**My assets** is a fifth thing on that tab, above the bundled catalogue: the files
the person added themselves. They are different promises, not two views of one
library — a bundled sound can always be regenerated byte for byte, while a file
somebody added exists only as the copy the library keeps — so a row says which it
is rather than leaving the question to a tooltip.

Adding a file asks for its facts and then copies it: the name defaulting to the
file's own stem, the licence defaulting to **All rights reserved**, and four
checkboxes for the facts a shipping decision reads (a released video must credit
this; a paid video may use it; a modified version may be shared; and a derivative
must carry the same licence). The license *name* is free text, because the four
booleans are the part a program can act on and the name is the part a person reads
when they look it up.

Every row states whether its copy is still the file that was added. A row whose
copy changed says so and says what it means: the licence line describes the file
that was added, and editing a copy in place produced a different file. Silence is
the good answer, and it is only an answer because the digest is stored — the state
is drawn on intact rows too, so a person can tell "checked and fine" from "nothing
was checked".

A build that cannot read the library draws no **My assets** section at all rather
than an empty one. "You added nothing" and "this build cannot see what you added"
are different statements, and the second one shown as the first is data loss from
the person's point of view.

An action that needs a project is visibly unavailable with its reason, never a
silent no-op: adding a text look or a sound without an open project states what
is missing.

## Editor layout

- One bar per zone: project name and save state, undo/redo, project menu, export,
  command palette — primary actions right-aligned.
- Tabbed library (Media / Text / Audio / Motion) instead of a placeholder icon
  rail. No dead entries: every control opens a real panel.
- Centre viewer with transport, timecode, a canvas menu (landscape, portrait and
  square presets, or match the first clip) and transform/crop affordances. Full
  screen repeats the transport with pause, ±5 s, scrub bar, elapsed/total time and
  speed. The export dialog offers profile, quality and resolution in one place.
- Right rail with the **Assistant** and an optional advanced **Inspector** tab.
  The assistant is the default surface; the inspector keeps human units, presets
  and a sticky action row, and is hidden until **Settings → General → Show
  inspector panel** or the palette's **Show Inspector Panel** reveals it. Both
  reuse the same slot over one project state instead of adding a region.
- Bottom timeline with thumbnail/waveform clips, visible trim handles, context
  menu, markers, snapping, and one control row (zoom, Fit, Snap, create menu).
  Selecting a media clip adds its speed control to that strip, and an audio clip
  adds a volume (gain) control; both write the ordinary typed commands and keep
  their values in the advanced inspector.
- The Audio tool exposes **Record voice…**, **Generate voiceover…**,
  **Generate music…** and **Speech model…** next to import/add-track; the speech
  picker states when the build has no local runtime, disables **Use model** then,
  and offers a **Download** action on each not-installed row when it does. Each opens one dialog that owns the offline synthesis,
  import, placement and (for music) optional ducking, then refreshes through the
  normal project reads. The music dialog leads with a **Describe the music**
  field: one sentence in Vietnamese or English is read for mood, bpm, length and
  drum intent, the interpreted values replace the fine-tune controls and a
  readback line shows exactly what will be generated; one-tap examples start a
  common request, and **Variation** reseeds the bed without changing the read.
  **Record voice…** will not close while a take runs — Cancel, Escape and the
  barrier all say why — and tearing the dialog down stops the capture instead of
  leaving the microphone open. On the Web page the browser's MediaRecorder records the
  take and the host imports it; the desktop dialog's **Save as sample** action is not
  on the page.
  Generation is a bounded batch of ordinary commands, not
  a second project model. The voice a narration run uses is chosen in
  **Settings → Narration**, where it can be searched and previewed at the
  configured rate, with the sample spoken in the voice's own language. The Generate
  voiceover dialog also picks the source: installed voices, a cloud provider, or
  a **Local server** with voice cloning; a local server needs no key and can
  enrol a recorded or chosen 3–8 s reference clip as a cloned voice after a
  rights acknowledgement. **Settings → Narration** keeps governing the
  installed-voice fallback and says so when the active source is a local server
  or a cloud provider. The dialog previews the chosen voice with one sample line (the first script line,
  or a short Vietnamese default) before a full run, for installed and local
  voices alike. Switching
  the source keeps the last voice chosen for each source, and a choice made in
  Settings becomes the next run's default. The same
  Settings panel holds the cloud provider cards (key save/test/remove, Azure
  region, ElevenLabs personal-voice creation from a recorded WAV sample); keys
  live in the macOS keychain, not in this app's files.
- **Settings → Resources & updates** (also a Home quick action) is the
  clean-machine surface: it checks the packaged FFmpeg, speech runtime and `or`
  CLI, links to the assistant harness, opens the speech-model manager when a
  project is open, and checks the public GitHub release. A newer DMG downloads to
  Downloads and opens for the user to drag into Applications; the app never
  replaces itself silently. Optional model and harness downloads stay explicit.
  The section opens with two measured panels, not prose: **This machine**
  (platform, processors, memory, free space on the volume that will hold an
  export, with a warning naming the staging headroom when the disk is short) and
  **Export formats** (MP4/WebM/lossless as Ready or Unavailable, naming the
  encoder this build would use). Both read the engine and the host; neither
  keeps its own list of what "should" work.
- **Settings → Performance** answers what this machine can encode and lets the
  person choose how. It reports the processor, the GPU adapter and backend the
  preview device actually opened (or why none did), the decoders this build
  carries, and every H.264 candidate with whether it opened; then offers
  Recommended, Maximum performance, Balanced and Compatibility, an encoder
  override, a graphics-backend choice that applies at the next start, and
  Reset to recommended. The plan line names the chosen encoder
  and any fallback, so a profile never claims acceleration that was not
  measured. The export dialog shows the same profile row and the encoder the
  file will use. It sits beside Resources rather than inside it: Resources asks
  whether the installation is complete, Performance asks how work should run.

  Optional components follow one lifecycle: **install** downloads a pinned asset
  after showing its source, version, licence, size and checksum; **repair**
  reinstalls over a half-installed folder; **remove** deletes only the files the
  setup recorded in `<runtime>/.or-speech-install.json` and leaves anything the
  user put there by hand, which is why a hand-copied runtime refuses removal
  instead of guessing.
- Status/snackbar feedback goes through the shared snackbar so shell and editor
  cannot diverge.

## Guided mode

Guided mode is the beginner surface and it is a preference, not a second
editor. It is stored in `editor-settings.json` beside the inspector preference
and changes only what is shown, never what a command does or what a project
file holds. A version-1 settings file opens in guided mode.

- **Next-step step.** The step trails the timeline toolbar as one compact item
  that names the next useful action and offers it as a single button: import
  media, add the first clip, add a title, add sound, then export. It lives in
  the toolbar rather than its own band so it can never change a pane's height,
  push an existing control out of reach, or place a clip under a transient
  snackbar; the toolbar already scrolls, so a narrow window still reaches every
  tool. The step is derived from the open project's read model (media count,
  clip count, whether a text or audio clip exists, and whether this session has
  exported), so it disappears on its own as the work is done instead of
  tracking a tutorial. It can be dismissed on its own; that is a separate
  preference from guided mode, and Settings owns the switch that brings it
  back.
- **Export by intent.** The same export command and the same three output
  profiles back a dialog that leads with what the file is for — share or
  upload, smaller file, highest quality, keep every pixel — and states the real
  container and limitation under each choice. A choice maps onto the existing
  profile, quality and resolution fields; **Advanced settings** reveals those
  fields unchanged. Nothing about the job, staging or validation path differs.
- **Composition guides.** Title-safe (10%), action-safe (5%), thirds and centre
  draw over the preview only, for the program frame and for fullscreen. They
  are painted in Flutter after presentation, never handed to a renderer, and
  never appear in an exported frame. `G` toggles them when no text field has
  focus and the viewer guide button toggles the same preference.
- **Settings** carries the three switches in its own **Editor** panel, beside
  the narration settings that own the voice: guided mode, next-step tips,
  composition guides, plus the inspector preference. Each writes the shared
  store, so the shell, the editor and the next launch agree.

## Interaction rules

- Keyboard and pointer have parity: every transport, timeline and edit verb is
  reachable by key, menu, palette and pointer where applicable. `Cmd/Ctrl+Shift+A`
  opens the assistant rail, and the palette exposes both rail tabs.
- Shortcuts resolve through the single shell `Shortcuts`/`Actions` map and do not
  fire while a text field has focus.
- Every binding is readable on screen: `?` (Shift+slash) or `Ctrl/Cmd+/` opens
  the shortcut sheet, the palette carries **Keyboard Shortcuts**, and the
  library's Guide tab ends with a pointer to both. The sheet is a mirror of the
  shell map in BOTH directions, and `test/shortcut_sheet_test.dart` fails when a
  key is bound without a printed row AND when a printed chord does not dispatch:
  the sheet promised `Ctrl/⌘ N`, `Ctrl/⌘ O` and `Ctrl/⌘ ⇧ I` while nothing bound
  the first two — a menu's `shortcut:` is a displayed label that Flutter does not
  handle — and the third was really a bare `Shift+I`. `Ctrl/⌘ ,` was in the menu
  bar and absent here. All four now dispatch, and a second lane fails when a
  command chord exists only as a menu label, and a further lane compares key AND
  modifier, because key names alone hide `Ctrl/⌘ C`/`Ctrl/⌘ V` (copy and paste a
  clip, bound at `app_shell.dart:273-274`) behind the `C`/`V` they share with
  blade mode. The Library Guide draws that same
  list — `test/library_screen_test.dart` walks every row of `orShortcutGroups`
  and fails when the guide stops drawing one, and `test/library_catalog_test.dart`
  fails when the zoom step names a key the map does not bind to
  `ZoomTimelineIntent`. `?` is bound
  as slash plus shift because the logical key stays slash on a real keyboard —
  binding `question` looks right and never fires.
- One gesture dispatches one command; no optimistic edit geometry in Flutter.
- Simple and Advanced modes are visibility preferences over the same state and
  commands. Hiding a control never forks or removes project data.
- Mobile/compact layout exposes the same semantics as the desktop rail, with
  selection carried by fill and border, not colour alone.
- The editor stacks below 980 px (earlier than the 760 px shell breakpoint) and
  reaches every tool through the dock sheet: a small window keeps the viewer at
  a usable width instead of squeezing three panes, and losing a pane never means
  losing a feature.
- The menu bar renders from one description of the verbs: macOS draws the
  native bar, Windows and Linux draw an in-window bar in the same shell. Both
  disable the same entries under the same conditions, so a verb added once
  appears on every platform.

## A restored tab comes back where it was

A tab remembers where the person left it: the playhead, the timeline's zoom and
its horizontal scroll. All three are re-applied when the window reopens, and each
is read at SAVE time rather than accumulated by a stream — a map that some event
fills is a map that is filled when that event happens and empty when it does not.

The view is different from the playhead in one way worth stating: the timeline
panel REPORTS when its zoom or scroll moves, because a drag notifies on every
frame and the shell sees neither. The report is de-duplicated, so a notification
that changed nothing does not rewrite the file, and the save it triggers is
debounced by 400 ms. A restore waits for the horizontal scroller to exist instead
of firing one post-frame jump — the restore runs while the project is still
opening, so the first frame has no scroll position, and a single jump kept the
zoom and silently dropped the offset.

Only the tab in front has a live panel, so only its view is written on a change;
the others keep what they recorded when they were last in front. That is the same
rule the playhead follows, for the same reason: asking an unmounted panel would be
inventing a number. A zoom outside 0.125..8 opens at the nearest supported value,
and a scroll past the end of a project that got shorter opens at its end.

## Rules

- Flutter keeps presentation state only: navigation, panel layout, selection,
  input, bounded read-model caches. Never a second editable project model.
- New features use a lightweight static descriptor (id, label, icon, group,
  availability, command IDs, panel, inspector sections, shortcut metadata); do
  not build a plugin framework for it.
- Every visible action must work or be visibly unavailable — no silent dead ends.
- A voiceover batch is several validated commands (one per imported line and one
  caption import), so it is several undo steps; the notice says what was added.
  Music ducking is one `timeline.clip.duck` command and therefore one undo step.

## Where

- `apps/or_app/lib/` — shell, panels, inspector, timeline widgets, palette, menus
- `apps/or_app/test/` — widget guards for the invariants above

## Where — library data

- `apps/or_app/lib/library/` — `project_templates.dart`, `text_presets.dart`,
  `sound_library.dart` (deterministic WAV synthesis), `usage_guide.dart`
- `apps/or_app/lib/screens/library_screen.dart` — the four tabs and their
  unavailable states
- `apps/or_app/lib/production/welcome_store.dart` — the first-run preference
- `crates/or_core/src/user_asset.rs` — the person's own library: copy, digest,
  licence facts, state and cap
- `apps/or_app/lib/screens/asset_catalog_panel.dart` — the bundled catalogue, as a
  library tab with a search field, one chip per kind and a licence line
- `apps/or_app/lib/screens/user_asset_panel.dart` — **My assets**, and the dialog
  that collects an entry's facts

## Related

- [editing.md](editing.md)
- [design/design-language.md](../design/design-language.md)
- [operations/ui-harness.md](../operations/ui-harness.md)
- [../specs/features/workspace-ui/spec.md](../specs/features/workspace-ui/spec.md) — the normative contract this document describes
