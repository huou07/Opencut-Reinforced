/// The editable controls of one effect stored on a timeline track.
///
/// The bridge carries an effect's values as three flat slots (`amount_milli`,
/// `radius_milli`, `levels`) plus the effect id. Those slots are a wire shape,
/// not the effect's own names: glitch stores its band in the amount slot and
/// its distance in the radius slot. This file is the single table that maps
/// those slots to the schema names and the units a person edits, so the track
/// effects dialog and the Web track-state writer cannot disagree.
class TrackEffectFieldSpec {
  const TrackEffectFieldSpec({
    required this.slot,
    required this.storageName,
    required this.label,
    required this.factor,
    required this.min,
    required this.max,
    this.decimals = 1,
    this.integer = false,
  });

  /// One of `amount`, `radius`, `levels`.
  final String slot;

  /// The name in the effect's own wire parameters map.
  final String storageName;

  final String label;

  /// Stored value = displayed value × factor.
  final double factor;

  final double min;
  final double max;
  final int decimals;
  final bool integer;
}

const _amountPercent = TrackEffectFieldSpec(
  slot: 'amount',
  storageName: 'amount_milli',
  label: 'Amount (%)',
  factor: 10,
  min: -100,
  max: 100,
);
const _amountPositivePercent = TrackEffectFieldSpec(
  slot: 'amount',
  storageName: 'amount_milli',
  label: 'Amount (%)',
  factor: 10,
  min: 0,
  max: 400,
);
const _basisPercent = TrackEffectFieldSpec(
  slot: 'amount',
  storageName: 'amount_basis_points',
  label: 'Amount (%)',
  factor: 100,
  min: 0,
  max: 100,
);
const _radiusPixels0to64 = TrackEffectFieldSpec(
  slot: 'radius',
  storageName: 'radius_milli',
  label: 'Radius (px)',
  factor: 1000,
  min: 0,
  max: 64,
  decimals: 2,
);
const _radiusPixels0to32 = TrackEffectFieldSpec(
  slot: 'radius',
  storageName: 'radius_milli',
  label: 'Radius (px)',
  factor: 1000,
  min: 0,
  max: 32,
  decimals: 2,
);
const _radiusPixels0to128 = TrackEffectFieldSpec(
  slot: 'radius',
  storageName: 'radius_milli',
  label: 'Radius (px)',
  factor: 1000,
  min: 0,
  max: 128,
  decimals: 2,
);

/// The controls a known effect exposes, or null for an effect this table does
/// not know (the caller then keeps its stored values and shows no editors).
List<TrackEffectFieldSpec>? trackEffectFields(String id) => switch (id) {
  'brightness' => const [_amountPercent],
  'contrast' || 'saturation' => const [_amountPositivePercent],
  'vignette' => const [
    TrackEffectFieldSpec(
      slot: 'amount',
      storageName: 'amount_milli',
      label: 'Amount (%)',
      factor: 10,
      min: 0,
      max: 400,
    ),
  ],
  'gaussian_blur' => const [_radiusPixels0to128],
  'exposure' => const [
    TrackEffectFieldSpec(
      slot: 'amount',
      storageName: 'stops_milli',
      label: 'Stops',
      factor: 1000,
      min: -4,
      max: 4,
      decimals: 2,
    ),
  ],
  'temperature' || 'tint' || 'vibrance' => const [
    TrackEffectFieldSpec(
      slot: 'amount',
      storageName: 'amount_milli',
      label: 'Amount (%)',
      factor: 10,
      min: -100,
      max: 100,
    ),
  ],
  'hue_rotate' => const [
    TrackEffectFieldSpec(
      slot: 'amount',
      storageName: 'degrees_milli',
      label: 'Degrees',
      factor: 1000,
      min: -360,
      max: 360,
    ),
  ],
  'sharpen' => const [
    TrackEffectFieldSpec(
      slot: 'amount',
      storageName: 'amount_milli',
      label: 'Amount (%)',
      factor: 10,
      min: 0,
      max: 400,
    ),
    _radiusPixels0to32,
  ],
  'posterize' => const [
    TrackEffectFieldSpec(
      slot: 'levels',
      storageName: 'levels',
      label: 'Levels',
      factor: 1,
      min: 2,
      max: 64,
      integer: true,
    ),
  ],
  'motion_blur' => const [
    TrackEffectFieldSpec(
      slot: 'amount',
      storageName: 'distance_milli',
      label: 'Distance (px)',
      factor: 1000,
      min: 0,
      max: 64,
      decimals: 2,
    ),
    TrackEffectFieldSpec(
      slot: 'radius',
      storageName: 'angle_milli_degrees',
      label: 'Angle (°)',
      factor: 1000,
      min: -360,
      max: 360,
    ),
  ],
  'spin_blur' => const [
    TrackEffectFieldSpec(
      slot: 'amount',
      storageName: 'sweep_milli_degrees',
      label: 'Sweep (°)',
      factor: 1000,
      min: -180,
      max: 180,
    ),
  ],
  'zoom_blur' => const [
    TrackEffectFieldSpec(
      slot: 'amount',
      storageName: 'amount_basis_points',
      label: 'Amount (%)',
      factor: 100,
      min: 0,
      max: 60,
    ),
  ],
  'glow' => const [_radiusPixels0to64, _basisPercent],
  'grain' => const [
    _basisPercent,
    TrackEffectFieldSpec(
      slot: 'radius',
      storageName: 'size_hundredths',
      label: 'Size',
      factor: 1,
      min: 1,
      max: 16,
      integer: true,
    ),
  ],
  'shadow_highlight' => const [
    TrackEffectFieldSpec(
      slot: 'amount',
      storageName: 'lift_basis_points',
      label: 'Lift shadows (%)',
      factor: 100,
      min: 0,
      max: 100,
    ),
    TrackEffectFieldSpec(
      slot: 'radius',
      storageName: 'recover_basis_points',
      label: 'Recover highlights (%)',
      factor: 100,
      min: 0,
      max: 100,
    ),
  ],
  'clarity' => const [
    TrackEffectFieldSpec(
      slot: 'amount',
      storageName: 'amount_basis_points',
      label: 'Clarity (%)',
      factor: 100,
      min: 0,
      max: 100,
    ),
    TrackEffectFieldSpec(
      slot: 'radius',
      storageName: 'radius_milli',
      label: 'Radius (px)',
      factor: 1000,
      min: 1,
      max: 64,
      decimals: 2,
    ),
  ],
  'pixelate' => const [
    TrackEffectFieldSpec(
      slot: 'radius',
      storageName: 'size_milli',
      label: 'Block size (px)',
      factor: 1000,
      min: 1,
      max: 200,
      decimals: 2,
    ),
  ],
  'glitch' => const [
    TrackEffectFieldSpec(
      slot: 'amount',
      storageName: 'band_milli',
      label: 'Band height (%)',
      factor: 10,
      min: 1,
      max: 100,
    ),
    TrackEffectFieldSpec(
      slot: 'radius',
      storageName: 'distance_milli',
      label: 'Displacement (px)',
      factor: 1000,
      min: 0,
      max: 200,
      decimals: 2,
    ),
  ],
  'edge_detect' => const [
    TrackEffectFieldSpec(
      slot: 'amount',
      storageName: 'amount_basis_points',
      label: 'Edge strength (%)',
      factor: 100,
      min: 0,
      max: 100,
    ),
  ],
  'sketch' => const [
    TrackEffectFieldSpec(
      slot: 'amount',
      storageName: 'amount_basis_points',
      label: 'Pencil strength (%)',
      factor: 100,
      min: 0,
      max: 100,
    ),
  ],
  'vhs' => const [
    TrackEffectFieldSpec(
      slot: 'amount',
      storageName: 'scanline_basis_points',
      label: 'Scanlines (%)',
      factor: 100,
      min: 0,
      max: 100,
    ),
    TrackEffectFieldSpec(
      slot: 'radius',
      storageName: 'chroma_shift_milli',
      label: 'Chroma bleed (px)',
      factor: 1000,
      min: 0,
      max: 100,
      decimals: 2,
    ),
  ],
  _ => null,
};

String trackEffectLabel(String id) => switch (id) {
  'gaussian_blur' => 'Gaussian blur',
  'hue_rotate' => 'Hue rotate',
  'motion_blur' => 'Motion blur',
  'spin_blur' => 'Spin blur',
  'zoom_blur' => 'Zoom blur',
  'shadow_highlight' => 'Shadow / highlight',
  'edge_detect' => 'Edge detect',
  'vhs' => 'VHS',
  _ =>
    id
        .split('_')
        .map(
          (word) => word.isEmpty
              ? word
              : '${word[0].toUpperCase()}${word.substring(1)}',
        )
        .join(' '),
};

/// The flat slots a stored parameters map means for a known effect.
///
/// Core stores effects as `{kind, parameters: {name: value}}`. The track
/// read path on the Web receives that map, so it must translate the effect's
/// own names back to the three slots the bridge carries. Unknown effects keep
/// their map and leave the slots unset rather than guessing.
({int? amount, int? radius, int? levels}) trackEffectSlots(
  String id,
  Map<String, Object?> parameters,
) {
  int? read(String name) {
    final value = parameters[name];
    return value is int ? value : null;
  }

  final fields = trackEffectFields(id);
  if (fields == null) {
    return (
      amount: read('amount_milli'),
      radius: read('radius_milli'),
      levels: read('levels'),
    );
  }
  int? slot(String slot) {
    for (final field in fields) {
      if (field.slot == slot) {
        final value = read(field.storageName);
        if (value != null) return value;
      }
    }
    return null;
  }

  return (
    amount: slot('amount'),
    radius: slot('radius'),
    levels: slot('levels'),
  );
}

String trackEffectFieldText(TrackEffectFieldSpec spec, String? stored) {
  final value = int.tryParse(stored ?? '');
  if (value == null) return '';
  if (spec.integer) return '$value';
  final display = value / spec.factor;
  return display
      .toStringAsFixed(spec.decimals)
      .replaceFirst(RegExp(r'\.?0+$'), '');
}

int? parseTrackEffectField(TrackEffectFieldSpec spec, String text) {
  final raw = text.trim();
  if (raw.isEmpty) return null;
  if (spec.integer) {
    final value = int.tryParse(raw);
    if (value == null) return null;
    if (value < spec.min || value > spec.max) return null;
    return value;
  }
  final value = double.tryParse(raw);
  if (value == null || !value.isFinite) return null;
  if (value < spec.min || value > spec.max) return null;
  return (value * spec.factor).round();
}

/// The tagged parameters map for one track effect, built from the flat slots.
///
/// Returns null when this build does not know the effect's parameter names;
/// callers must not invent them.
Map<String, Object?>? trackEffectParameters({
  required String id,
  int? amountMilli,
  int? radiusMilli,
  int? levels,
}) {
  final fields = trackEffectFields(id);
  if (fields == null) return null;
  final values = <String, Object?>{};
  for (final field in fields) {
    final stored = switch (field.slot) {
      'amount' => amountMilli,
      'radius' => radiusMilli,
      'levels' => levels,
      _ => null,
    };
    if (stored != null) values[field.storageName] = stored;
  }
  return values;
}
