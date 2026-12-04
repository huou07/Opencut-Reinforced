/// Where a layer sits, in the engine's own units.
///
/// A value type rather than four numbers passed around: a preset is a claim
/// about a PLACEMENT, and a row that set three of its four fields would look
/// chosen and put the picture somewhere nobody asked for.
class ClipLayout {
  const ClipLayout({
    required this.xMilliCanvas,
    required this.yMilliCanvas,
    required this.scaleXMilli,
    required this.scaleYMilli,
  });

  /// Translation across the canvas, in milli-canvas units: 1 000 is the width of
  /// the whole canvas, which is also what the inspector's X field shows as 100 %.
  final int xMilliCanvas;

  /// Translation down the canvas. POSITIVE IS DOWN, which is also what the
  /// inspector's Y field shows: the renderer negates this into the clip space
  /// its shader works in, so the stored value is a screen measurement rather
  /// than a clip-space one (`crates/or_render/tests/layer_footprint.rs` holds
  /// the direction down).
  final int yMilliCanvas;

  /// Width as a fraction of the canvas, in milli: 1 000 is unchanged.
  final int scaleXMilli;

  /// Height as a fraction of the canvas, in milli.
  final int scaleYMilli;

  @override
  bool operator ==(Object other) =>
      other is ClipLayout &&
      other.xMilliCanvas == xMilliCanvas &&
      other.yMilliCanvas == yMilliCanvas &&
      other.scaleXMilli == scaleXMilli &&
      other.scaleYMilli == scaleYMilli;

  @override
  int get hashCode =>
      Object.hash(xMilliCanvas, yMilliCanvas, scaleXMilli, scaleYMilli);
}

/// The placements a person asks for by name.
///
/// They exist because the arithmetic is not obvious: a layer is a full quad
/// scaled about the canvas CENTRE, so a half-width picture covering the left
/// half is not at X -50 — it is at X -25, because its own centre has to land a
/// quarter of the canvas left of middle. Getting that wrong is the difference
/// between a split screen and a picture half off the edge, and the presets make
/// the arithmetic one place instead of every user's head.
enum ClipLayoutPreset {
  fill,
  cornerTopLeft,
  cornerTopRight,
  cornerBottomLeft,
  cornerBottomRight,
  leftHalf,
  rightHalf,
  topHalf,
  bottomHalf,
  centreSmall,
}

extension ClipLayoutPresetValues on ClipLayoutPreset {
  String get label => switch (this) {
    ClipLayoutPreset.fill => 'Fill',
    ClipLayoutPreset.cornerTopLeft => 'Top left',
    ClipLayoutPreset.cornerTopRight => 'Top right',
    ClipLayoutPreset.cornerBottomLeft => 'Bottom left',
    ClipLayoutPreset.cornerBottomRight => 'Bottom right',
    ClipLayoutPreset.leftHalf => 'Left half',
    ClipLayoutPreset.rightHalf => 'Right half',
    ClipLayoutPreset.topHalf => 'Top half',
    ClipLayoutPreset.bottomHalf => 'Bottom half',
    ClipLayoutPreset.centreSmall => 'Centre 50%',
  };

  /// The key a chip carries.
  String get key => name;

  /// The placement this preset writes.
  ///
  /// Every number is derived from the half-quadrant rule above: a layer at
  /// scale `s` covers `s` of the canvas and its centre sits wherever the
  /// translation puts it, so a quarter-canvas offset is 250 milli.
  ClipLayout get layout => switch (this) {
    ClipLayoutPreset.fill => const ClipLayout(
      xMilliCanvas: 0,
      yMilliCanvas: 0,
      scaleXMilli: 1000,
      scaleYMilli: 1000,
    ),
    ClipLayoutPreset.cornerTopLeft => const ClipLayout(
      xMilliCanvas: -250,
      yMilliCanvas: -250,
      scaleXMilli: 500,
      scaleYMilli: 500,
    ),
    ClipLayoutPreset.cornerTopRight => const ClipLayout(
      xMilliCanvas: 250,
      yMilliCanvas: -250,
      scaleXMilli: 500,
      scaleYMilli: 500,
    ),
    ClipLayoutPreset.cornerBottomLeft => const ClipLayout(
      xMilliCanvas: -250,
      yMilliCanvas: 250,
      scaleXMilli: 500,
      scaleYMilli: 500,
    ),
    ClipLayoutPreset.cornerBottomRight => const ClipLayout(
      xMilliCanvas: 250,
      yMilliCanvas: 250,
      scaleXMilli: 500,
      scaleYMilli: 500,
    ),
    ClipLayoutPreset.leftHalf => const ClipLayout(
      xMilliCanvas: -250,
      yMilliCanvas: 0,
      scaleXMilli: 500,
      scaleYMilli: 1000,
    ),
    ClipLayoutPreset.rightHalf => const ClipLayout(
      xMilliCanvas: 250,
      yMilliCanvas: 0,
      scaleXMilli: 500,
      scaleYMilli: 1000,
    ),
    ClipLayoutPreset.topHalf => const ClipLayout(
      xMilliCanvas: 0,
      yMilliCanvas: -250,
      scaleXMilli: 1000,
      scaleYMilli: 500,
    ),
    ClipLayoutPreset.bottomHalf => const ClipLayout(
      xMilliCanvas: 0,
      yMilliCanvas: 250,
      scaleXMilli: 1000,
      scaleYMilli: 500,
    ),
    ClipLayoutPreset.centreSmall => const ClipLayout(
      xMilliCanvas: 0,
      yMilliCanvas: 0,
      scaleXMilli: 500,
      scaleYMilli: 500,
    ),
  };
}
