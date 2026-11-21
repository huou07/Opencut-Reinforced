# A move that also cleared the grade

The viewer's transform overlay is the one place a person drags a picture. Three
layers, each written separately, agreed that a gesture which says where a clip
goes also states everything else about it — and filled the things it was not
asked about with defaults.

## What happened

Dragging, scaling or rotating a selected clip, or nudging it with the arrow keys,
sent a value rebuilt field by field:

```dart
// viewer_transform_overlay.dart, before
ProjectTimelineVisualSettings withTransform(ProjectTimelineVisualSettings base, {...}) {
  return ProjectTimelineVisualSettings(
    xMilliCanvas: …,  yMilliCanvas: …,  scaleXMilli: …,  scaleYMilli: …,
    rotationMilliDegrees: …,
    cropLeftBasisPoints: …, …,
    opacityBasisPoints: …, brightnessAmountMilli: …, …
    // 25 of 75 fields. mask, blend, chromaKey, curves, wheels, lut,
    // adjustment, audio, effectStack, bypassedEffects and every extended
    // grade are simply absent.
  );
}
```

The gateway then wrote the absent values back, because it had been given no way
to tell "the same mode" from "no opinion":

```dart
// rust_project_gateway.dart, before
updateBlend: true, updateMask: true, updateChromaKey: true,
maskShapeKind: settings.maskShapeKind ?? 0,
```

So a drag on a masked, keyed, screen-blended, exposure-graded clip stored: no
mask, blend `normal`, key colour green (0, 255, 0), and zero for every grade the
overlay did not name. Every pixel of the picture changed except the position.

The Reset button had the same shape in the same class of value. `_resetTarget()`
in `editor_inspector_panel.dart` rebuilt `ProjectTimelineVisualSettings.identity`
by hand, dropping `updateCurves`, `updateWheels`, `updateLut`,
`updateEffectStack` and `updateEffectBypass` — so Reset on a clip left its curves,
its wheels and its lookup table applied.

## Why it survived a green suite

The lane that existed, `viewer_transform_overlay_test.dart` group `withTransform`
"replaces only the transform fields", asserted exactly that:

```dart
expect(result.xMilliCanvas, …);
expect(result.cropLeftBasisPoints, …);
expect(result.opacityBasisPoints, …);
expect(result.scaleXMilli, …);
```

It checked the four fields the code was written to replace and never asked
whether anything else had changed — so the fixture never held a mask, a blend, a
key or a grade for the gesture to destroy. The Rust side had no lane at all: the
write lives inside a command that needs a live host with an imported clip, so
nobody had tested the guards in isolation.

The spec was already correct and the app contradicted it.
`docs/specs/features/effects-audio/spec.md:631` says `blend` is carried with an
`update_blend` flag "so a caller that only moves the picture never resets a mode
the user picked"; `:637-641` says the same of `mask`. Both flags existed in the
view (`crates/or_app_bridge/src/api/views.rs:789`, `:806`, `:820`) and both were
honoured by the writer (`project_clip_settings.rs:76`, `:91`, `:230`) — the app
sent them pre-set to `true`, and the read path had always sent them `false`
(`crates/or_app_bridge/src/api/project.rs:2599`), the "a read never claims a
write" convention. The rule was written; only the GUI broke it.

## The fix

Neither hand-written rebuild existed for a reason: both existed because there was
no other way to derive this value. `ProjectTimelineVisualSettings` had 75 fields
and gained a `copyWith` covering all of them plus the three `update*` flags
described below — 78 now. `withTransform` is one call:

```dart
return base.copyWith(
  xMilliCanvas: xMilliCanvas?.round(), yMilliCanvas: yMilliCanvas?.round(),
  scaleXMilli: scaleXMilli?.round(), scaleYMilli: scaleYMilli?.round(),
  rotationMilliDegrees: rotationMilliDegrees?.round(),
);
```

`updateBlend` / `updateMask` / `updateChromaKey` became fields of the value
(default `false`), the gateway forwards them instead of asserting them, and
`identity` sets all three so Reset can clear them. The inspector sets them to
`true` because the panel displays all three. `_resetTarget()` is
`base.copyWith(audio: ProjectTimelineAudioSettings.identity)`.

On the Rust side the apply step left `update_timeline_clip_visual_settings` and
became a pure function, so the guards are testable without a media fixture:

```rust
fn apply_visual_settings(
    visual: &mut VisualSettings,
    settings: &ProjectTimelineVisualSettingsView,
    project_path: Option<&std::path::Path>,
) -> Result<(), ProjectBridgeError>
```

## Proven red

Four lanes, each shown to fail before the fix lands:

| Lane | File | Red form |
|---|---|---|
| `a move keeps a mask, a blend, a key and a grade` | `apps/or_app/test/viewer_transform_overlay_test.dart` | the old `withTransform` returns a value with `mask == null` |
| `every copyWith carries every field of its class` | `apps/or_app/test/visual_settings_copy_test.dart` | the pre-fix class has no `copyWith` at all; later, deleting one line from any of the 16 copied classes names it and the dropped field |
| `the volume slider leaves the stage rack where it was` | `apps/or_app/test/widget_test.dart` | the pre-fix slider fails `Expected: <2500> / Actual: <null>` on `eq?.midGainMillidecibels` |
| `inspector-visual-reset` assertions | `apps/or_app/test/widget_test.dart` ("timeline selection supports Ctrl+D and zoom stays presentation-only", :4133) | restoring the hand-built `_resetTarget` fails `Expected: true / Actual: <false>` on `updateCurves` |
| `a_transform_only_update_keeps_the_mask_the_blend_and_the_key` | `crates/or_app_bridge/src/api/project_clip_settings.rs` `mod visual_write_tests` | changing `if settings.update_mask {` to `if settings.update_mask \|\| true {` fails `assertion left == right failed: the mask survives` (:1032); the sibling lanes "a stated mask…" and "a reset clears…" still pass, which is the point — only the did-not-say lane catches an unconditional write |

The copy-with lane is a source scan rather than a behaviour test because the
failure it prevents is a field *added later* without a matching parameter: that
compiles, analyzes clean, and loses data. It compares every
`^  final <type> <name>;$` in the class against every `^    <name>: ` in the
`copyWith` body, and separately checks that each `bool clear<X> = false` names a
nullable field and is actually read.

## Measured after the fix

```
flutter analyze --no-pub   → No issues found! (ran in 1.7s)
flutter test (or_app)      → 00:40 +847: All tests passed!  EXIT=0
cargo test -p or_app_bridge --lib → test result: ok. 210 passed; 0 failed; 13 ignored; finished in 15.69s
```

The integration lane `core_bridge_test.dart` (hosted-only, CI-executed) now
carries a screen blend, an inverted elliptical mask, a chroma key and a
brightness grade through a `withTransform` move and asserts on the way back that
the mask, the key, the blend and the grade are the values it wrote, that
`xMilliCanvas` moved by exactly 120, and that scale and rotation did not move.

## The same shape, one path over

The audio value has the identical defect, and one caller had it. The timeline's
volume slider is the control that only means "louder":

```dart
// app_shell.dart, before
settings: ProjectTimelineAudioSettings(
  gainMilliDecibels: (chosen * 1000).round(),
  panBasisPoints: current.panBasisPoints,
  fadeIn: current.fadeIn,
  fadeOut: current.fadeOut,
  noiseReductionDecibels: current.noiseReductionDecibels,
),
```

`ProjectTimelineAudioSettings` has 21 fields. The five above are the ones that
dialog shows. The EQ, the compressor, the echo and the gain and pan curves were
dropped — and, worse, four stages were not dropped but rewritten, because
`_rustAudioSettings` asserts `updateVoiceEnhance` / `updateReverb` / `updateChorus`
/ `updatePitch` to `true` on the documented rule that "stating a stage IS the
write" (`apps/or_app/lib/project/rust_project_gateway.dart:2479-2495`). A value
built without those stages states their absence, so moving a fader removed the
clip's voice enhancement, its room, its doubled voices and its shift, and sent
zeroed EQ and compressor fields under `updateEq: true`.

The fix is the same one line:

```dart
settings: current.copyWith(gainMilliDecibels: (chosen * 1000).round()),
```

Lane "the volume slider leaves the stage rack where it was" preloads a clip with
all seven stages and asserts every one survives a drag, and that the write states
neither the EQ nor the compressor. **Proven red** before the fix:
`Expected: <2500> / Actual: <null>` on `written.eq?.midGainMillidecibels`. The
hosted integration lane sets a room and a shift, moves the fader, saves, reopens
and finds all three in the file.

The guard grew with it. `visual_settings_copy_test.dart` now scans every class in
`apps/or_app/lib/project/project_gateway.dart` that has a `copyWith` — 16 of them,
180 fields — instead of the one class the defect was found in, and the clear-flag
lane now knows a cleared field may be nullable or may be a value with a companion
`present` flag (a gain curve is `bool gainCurvePresent` + `String gainCurve`).
**Proven red** by deleting `voices: voices ?? this.voices` from
`ProjectTimelineChorus.copyWith`:
`{ProjectTimelineChorus: {voices}}`.

## What this is not

- Not a change to the ENGINE contract. `VisualSettings` still takes a whole
  value; the flags are how a caller states which parts of it it means.
- Not an audit of the other values rebuilt by hand in the app. The pattern to
  look for is `ProjectTimeline<X>(…)` — a constructor call whose arguments are
  mostly `base.<field>` — next to a value type that has no `copyWith`.

## The same shape, one file over: a preference nobody touched

The third instance of this defect was not an edit at all. `EditorSettings`
(`apps/or_app/lib/production/editor_settings.dart`) holds nine fields, and three
surfaces write the one file it lives in. Two of them rebuilt it from the fields
they happened to draw:

- `apps/or_app/lib/screens/editor_shell_preview_screen.dart:547` `_currentSettings`
  was `EditorSettings(showInspector: …, simpleMode: …, showGuides: …,
  tipsDismissed: …)` — a value rebuilt from four booleans. Every guide toggle,
  every `G` keypress and every guided-row dismissal therefore wrote the file back
  without `preferredH264Encoder`, `graphicsBackend` or `hardwareFingerprint`.
- `apps/or_app/lib/production/editor_settings.dart` `EditorSettings.copyWith`
  listed eight of the nine fields: `preferredH264Encoder` was assigned from
  itself, not from the parameter. So the Performance panel's own backend choice
  (`apps/or_app/lib/updates/performance_panel.dart:439`
  `settings.copyWith(graphicsBackend: value)`) silently cleared the encoder the
  same panel had just pinned.

And the screen did not even write the file the rest of the window read: it
constructed its own `EditorSettingsStore()` in `initState`, so Settings, the
Performance panel and the editor were three stores over one path.

The fix has three parts. `EditorSettings.copyWith` now states every field, with
`clearPreferredH264Encoder` for the nullable one and
`withPreferredH264Encoder` re-expressed as `copyWith(...)` so the special case
cannot drift again. `EditorSettingsStore` remembers `lastKnown` and offers
`update(change)`, which applies a change to the freshest value it knows — one
window, one store, one authority. The shell passes its own store to
`EditorShellPreviewScreen` and `SettingsScreen`, and the editor keeps the whole
loaded value instead of four booleans, so a change it makes starts from what the
file actually holds.

### Proven red

| Lane | Interference | Failure |
|---|---|---|
| `apps/or_app/test/widget_test.dart::a guide toggle leaves the pinned encoder and the backend alone` | restoring `_currentSettings` as the four-boolean rebuild | `Expected: 'h264_vaapi' / Actual: <null>` |
| the same lane before the store seam | the screen built its own store | `Expected: true / Actual: <false>` on `saved.showGuides` — the write never reached the injected file |
| `apps/or_app/test/visual_settings_copy_test.dart::every copyWith states every field of its class` | deleting the `preferredH264Encoder:` line from `EditorSettings.copyWith` | `Actual: {'EditorSettings': Set:['preferredH264Encoder']}` |

The scanning lane earned its place here: it found `EditorSettings.copyWith`
before any test did, and it had to be rewritten twice to stop being vacuous —
its first version scanned the `copyWith` parameter list as well as the value it
builds (so `String? preferredH264Encoder,` counted as "stated"), and its second
ran past the expression into the methods that follow (so `toJson`'s fields
counted too). It now scans every `lib/**/*.dart` for classes that declare a
`copyWith`, skips widgets (Flutter's own `copyWith` refills arguments rather than
copying state), and reads only the value the copy builds.

### Measured after the fix

- `flutter analyze --no-pub` → `No issues found! (ran in 2.3s)`.
- `flutter test` in `apps/or_app` → `00:42 +854: All tests passed! EXIT=0`
  (was `+847` before this increment, `+848` after the fader fix, `+851` after
  the editor-preference fix, `+853` after the narration one, `+854` after the
  assistant one).
- `cargo test -p or_app_bridge --lib` on Debian with a rebuilt
  `.cargo/config.toml` → `test result: ok. 211 passed; 0 failed; 13 ignored`.

### The same shape, twice more: two stores over one file

The narration preferences are written by three surfaces — the Settings screen,
the voice management dialog and the voiceover dialog — and read by the installed
agent tools. Each built its own `NarrationSettingsStore`, so each had its own
`_pending` chain and its own idea of the file's contents; the doc comment's
"writes are serialized so two quick changes cannot interleave" held per
instance, which is the case that never happens. Saving the copy a surface read
when it opened put that copy back over anything written since: pin a voice in
the voiceover dialog, then save the Azure region in Settings, and the voice was
gone.

The store now has `lastKnown` and `update(change)`, and every writer uses it:
`apps/or_app/lib/screens/settings_screen.dart` `_saveNarration` takes a change,
`apps/or_app/lib/production/narration_settings_dialog.dart` `_save` applies its
four fields to the file's value instead of `widget.initial`, and
`apps/or_app/lib/production/voiceover_dialog.dart` uses `update` for both
`rememberEnrolment` and the inline draft. The cloud-voice panel no longer reports
a whole `NarrationSettings`: `onChanged` became
`onAzureRegionChanged(String)`, so the one field it owns is the one field it
states. `update` reads through the file rather than `lastKnown` precisely because
the three writers do not share an instance.

### Proven red

| Lane | Interference | Failure |
|---|---|---|
| `apps/or_app/test/widget_test.dart::a region change keeps a voice chosen after the screen opened` | `_saveNarration` saving the copy the screen read at open | `Expected: 'Mai' / Actual: ''` |

`apps/or_app/test/narration_settings_test.dart::an update keeps what another
store wrote in between` is the same claim without a widget tree: two stores over
one temporary directory, the second pins a voice, the first saves a region, and
both fields survive the reopen.

Two lessons from writing that lane. A `testWidgets` body runs inside fake async,
so a real file read never completes — the first version of the lane hung until
the harness killed it (`Shell subprocess crashed with SIGTERM (-15)`,
`did not complete`). `EditorSettingsStore` already had `loader`/`saver` seams for
exactly this reason, so `NarrationSettingsStore` gained the same two. And the
panel's region field had to be `ensureVisible`d before the tap, otherwise the tap
landed nowhere and the assertion failed with the region still empty — a failure
that looks like the bug and is not.

### A fifth time, where the value was right and the writer was cached

`assistant/settings.v1.json` has two writers as well: the assistant's own
settings dialog (through `AssistantController`, which loads the file once in
`initialize`) and the Settings screen's runtime panel, which pins a harness path
(`apps/or_app/lib/updates/resource_center.dart` `saveHarnessPath`). The
controller then saved `_settings` — the copy it read at start-up — so changing
the workspace mode erased a harness pinned since, and `setModel` /
`setReasoning` did the same.

`AssistantSettingsStore` gained `update(change)` (which awaits the pending write
before reading, because the file is what the two writers agree on),
`AssistantController.updateSettings` takes a change instead of a value, and the
dialog states only the fields on screen. `setModel` and `setReasoning` write
through `update` as well and adopt the result.

**Proven red** — restoring the cached-copy save in `updateSettings` makes
`apps/or_app/test/assistant_workspace_test.dart::a settings change keeps a
harness path pinned elsewhere` fail with `Expected: '/opt/dsh/bin/dsh' /
Actual: ''` and the reason line "the harness the runtime panel pinned must
survive".

### A sixth time, where the surface was right and the callback carried a value

`editor-settings.json` has three writers in one window: the editor shell, the
Settings screen and the Performance panel inside it. After the fifth fix all
three named changes, but the panel's callback still took an `EditorSettings`:

```dart
final ValueChanged<EditorSettings> onSettingsChanged;   // performance_panel.dart:30
...
_save(settings.copyWith(graphicsBackend: value), backend: value);  // :439
```

`settings` is `widget.settings`, which the Settings screen hands over as
`_editorSettings` — the copy it read when it opened. The panel merged into that
copy, and the callback then sent the whole value, so a backend choice wrote back
the encoder as it had been at open time. The screenshot looked right because the
panel redrew from the value it had just sent.

The panel now takes `ValueChanged<EditorSettingsChange>`
(`EditorSettings Function(EditorSettings current)`, declared next to
`EditorSettings`), `_save` receives a change, and every call site states one
field: the backend dropdown, the encoder dropdown, Reset, and the
post-frame fingerprint write. `SettingsScreen._saveEditor` takes a change too
and goes through `EditorSettingsStore.update`, so the file's value — not the
screen's copy — is what a change is applied to.

**Proven red twice**, both `Expected: 'h264_vaapi' / Actual: <null>` with the
reason "the encoder the performance panel pinned must survive":

| Lane | What was restored |
|---|---|
| `widget_test.dart::a guide switch keeps a preference the editor pinned` | `SettingsScreen._saveEditor` saving `change(_editorSettings)` instead of `_editorStore.update(change)` |
| `widget_test.dart::the performance panel keeps a preference the editor pinned` | the panel's `_save(settings.copyWith(graphicsBackend: value))` call site |

Measured after the fix: `flutter analyze --no-pub` → `No issues found!`;
`flutter test` → `00:42 +856: All tests passed!`; `OR_SKIP_ANDROID=1
./scripts/check-repo.sh` → `Repository hygiene checks passed (1429 tracked
files; …)`.

### What this is not

Not a redesign of the preference stores. `welcome.json` still has one writer, so
it keeps its plain `save`; `update` exists where more than one surface writes one
file — `editor-settings.json`, `narration-settings.json` and
`assistant/settings.v1.json`. The scanning lane does not check the Rust side, which carries
the same class of defect differently — there the guards are `update_*` flags and
the lanes in `crates/or_app_bridge` already cover them.
