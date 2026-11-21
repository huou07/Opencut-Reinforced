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

The value gained a `copyWith` covering all 75 fields, which is the actual cause:
neither hand-written rebuild existed for a reason, both existed because there was
no other way to derive this value. `withTransform` is now one call:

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
| `copyWith carries every field of the visual settings` | `apps/or_app/test/visual_settings_copy_test.dart` | the pre-fix class has no `copyWith` at all |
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

## What this is not

- Not a change to the ENGINE contract. `VisualSettings` still takes a whole
  value; the flags are how a caller states which parts of it it means.
- Not an audit of the other values rebuilt by hand in the app. The pattern to
  look for is `ProjectTimeline<X>(…)` — a constructor call whose arguments are
  mostly `base.<field>` — next to a value type that has no `copyWith`.
