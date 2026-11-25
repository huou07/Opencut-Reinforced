/// The one table that says what an effect is CALLED on every surface the app
/// draws, in both directions.
///
/// Three copies of this list existed and drifted apart in the same way:
///
/// - the catalogue id → `ProjectTimelineEffectKind` map the inspector used to
///   decide which effect a library pick should mark as named, which stopped at
///   `clarity`;
/// - the stack rows' label table, which stopped at kind 12 and drew "Effect 13"
///   for every effect after it;
/// - the engine's own `EffectReference::wire_name`, which is the authority.
///
/// The consequence of the first was not cosmetic: `modifiedEffects` is what
/// tells the bridge "the caller named this effect", so a Pixelate picked from
/// the library filled the block-size field, marked nothing, and Apply wrote
/// nothing while answering success.
///
/// The list is spelled once here, in the engine's own order, because the enum's
/// index IS the kind code the bridge numbers (`index + 1`). A lane reads
/// `wire_name` out of `crates/or_core/src/timeline.rs` and fails if a kind the
/// engine can send is missing here, which is the only way a hand-written copy of
/// a list stops falling behind.
library;

import 'package:or_app/project/project_gateway.dart';

/// Every effect kind, in the engine's wire order.
///
/// The order is the contract: `ProjectTimelineEffectKind` is declared in this
/// order and `rust_project_gateway.dart` sends `index + 1` as the kind code, so
/// a list that is complete but out of order would name the neighbouring effect.
const List<(ProjectTimelineEffectKind, String, String)> _kinds = [
  (ProjectTimelineEffectKind.brightness, 'brightness', 'Brightness'),
  (ProjectTimelineEffectKind.contrast, 'contrast', 'Contrast'),
  (ProjectTimelineEffectKind.saturation, 'saturation', 'Saturation'),
  (ProjectTimelineEffectKind.gaussianBlur, 'gaussian_blur', 'Blur'),
  (ProjectTimelineEffectKind.exposure, 'exposure', 'Exposure'),
  (ProjectTimelineEffectKind.temperature, 'temperature', 'Temperature'),
  (ProjectTimelineEffectKind.tint, 'tint', 'Tint'),
  (ProjectTimelineEffectKind.vibrance, 'vibrance', 'Vibrance'),
  (ProjectTimelineEffectKind.vignette, 'vignette', 'Vignette'),
  (ProjectTimelineEffectKind.sharpen, 'sharpen', 'Sharpen'),
  (ProjectTimelineEffectKind.posterize, 'posterize', 'Posterize'),
  (ProjectTimelineEffectKind.hueRotate, 'hue_rotate', 'Hue rotate'),
  (ProjectTimelineEffectKind.motionBlur, 'motion_blur', 'Motion blur'),
  (ProjectTimelineEffectKind.spinBlur, 'spin_blur', 'Spin blur'),
  (ProjectTimelineEffectKind.zoomBlur, 'zoom_blur', 'Zoom blur'),
  (ProjectTimelineEffectKind.glow, 'glow', 'Glow'),
  (ProjectTimelineEffectKind.grain, 'grain', 'Film grain'),
  (
    ProjectTimelineEffectKind.shadowHighlight,
    'shadow_highlight',
    'Shadow and highlight',
  ),
  (ProjectTimelineEffectKind.clarity, 'clarity', 'Clarity'),
  (ProjectTimelineEffectKind.pixelate, 'pixelate', 'Pixelate'),
  (ProjectTimelineEffectKind.glitch, 'glitch', 'Glitch'),
  (ProjectTimelineEffectKind.edgeDetect, 'edge_detect', 'Edge detect'),
  (ProjectTimelineEffectKind.sketch, 'sketch', 'Sketch'),
  (ProjectTimelineEffectKind.vhs, 'vhs', 'VHS'),
];

/// Every catalogue id an effect entry can carry, in kind order.
List<String> get effectKindCatalogIds => [
  for (final (_, wire, _) in _kinds) wire,
];

/// The kind a catalogue id names, or null when it names no effect.
///
/// Null is the honest answer for a transition entry, which carries a catalogue
/// id too and is not an effect at all.
ProjectTimelineEffectKind? effectKindForCatalogId(String id) {
  for (final (kind, wire, _) in _kinds) {
    if (wire == id) return kind;
  }
  return null;
}

/// The catalogue id a kind carries, in the engine's spelling.
String? effectKindCatalogId(ProjectTimelineEffectKind kind) {
  for (final (candidate, wire, _) in _kinds) {
    if (candidate == kind) return wire;
  }
  return null;
}

/// The word a stack row puts beside a kind code, for a person to read.
///
/// A code this build does not know still has to be drawn — a project written by
/// a newer build opens here rather than throwing — so an unknown code reads
/// "Effect N" rather than failing.
String effectKindLabel(int code) {
  for (final (kind, _, label) in _kinds) {
    if (kind.index + 1 == code) return label;
  }
  return 'Effect $code';
}
