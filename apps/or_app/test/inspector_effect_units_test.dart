import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/screens/editor_inspector_panel.dart';

/// A catalogue entry writes a number into a labelled field, so the number has to
/// be in that label's unit.
///
/// The entry carries the model's stored integers (`amount_milli`,
/// `radius_milli`, `levels`), and each field reads back with its own factor —
/// pixels are ×1000, percentages ×10, basis-pointercentages ×100, levels as
/// themselves. The mapper is the only place those two meet, and it had the blur
/// and sharpen radii dividing by 100 while their read-back multiplied by 1000,
/// so a tap on "Gaussian blur" filled the field with 40 for a 4 px radius and
/// applying it wrote a 40 px blur.
///
/// This lane holds every arm to its own read-back factor, using the catalogue's
/// real defaults (`crates/or_core/src/effect_catalog.rs`), so a future arm that
/// invents a third factor fails here instead of in a picture.
void main() {
  /// The factor the panel multiplies by when it reads the field back. Named per
  /// field, because the unit belongs to the field's label, not to the effect.
  const factors = <String, int>{
    'brightness': 10, // `Brightness (%)`
    'contrast': 10,
    'saturation': 10,
    'temperature': 10,
    'tint': 10,
    'vibrance': 10,
    'vignette': 10,
    'sharpen_amount': 10,
    'exposure': 1000, // `Exposure (stops)`
    'hue_rotate': 1000, // `Hue rotate (°)`
    'spin_blur_sweep': 1000, // `Spin blur (°)`
    'motion_blur_angle': 1000, // `Blur angle (°)`
    'motion_blur_distance': 1000, // `Motion blur (px)`
    'blur': 1000, // `Blur (px)`
    'sharpen_radius': 1000, // `Radius (px)`
    'glow_radius': 1000, // `Glow radius (px)`
    'clarity_radius': 1000, // `Clarity radius (px)`
    'pixelate_size': 1000, // `Pixelate block (px)`
    'glow_amount': 100, // `Glow amount (%)` of 10 000
    'grain_amount': 100, // `Grain (%)`
    'clarity_amount': 100, // `Clarity (%)`
    'shadow_lift': 100, // `Lift shadows (%)`
    'highlight_recover': 100, // `Recover highlights (%)`
    'zoom_blur_amount': 100, // `Zoom blur (%)`
    'grain_size': 1, // `Grain size`, a whole number
    'posterize_levels': 1, // `Posterize levels`
  };

  /// One catalogue default per id, exactly as `effect_entries()` carries it.
  const catalogue = <String, (int? amountMilli, int? radiusMilli, int? levels)>{
    'brightness': (100, null, null),
    'contrast': (200, null, null),
    'saturation': (200, null, null),
    'gaussian_blur': (null, 4000, null),
    'exposure': (500, null, null),
    'temperature': (300, null, null),
    'tint': (300, null, null),
    'vibrance': (400, null, null),
    'vignette': (1200, null, null),
    'sharpen': (1200, 2000, null),
    'posterize': (null, null, 8),
    'hue_rotate': (90000, null, null),
    'motion_blur': (8000, 0, null),
    'spin_blur': (40000, null, null),
    'zoom_blur': (3000, null, null),
    'glow': (5000, 12000, null),
    'grain': (3000, 2, null),
    'shadow_highlight': (4000, 3000, null),
    'clarity': (3500, 24000, null),
    'pixelate': (null, 12000, null),
  };

  /// The value each catalogue arm reads its number from, in the model's units.
  int? sourceOf(String id, String field, (int?, int?, int?) entry) {
    final (amount, radius, levels) = entry;
    return switch (field) {
      'posterize_levels' => levels,
      'grain_size' => radius,
      // Radius-labelled fields read the radius slot, except the ones whose
      // catalogue arm puts the number in the amount slot with a different name.
      // The streak's arm is the odd pair: the distance is the amount slot and
      // the direction the radius slot, which is the order `entry_view` builds.
      'motion_blur_distance' => amount,
      'motion_blur_angle' => radius,
      'highlight_recover' => radius,
      _ when _isRadiusField(field) => radius,
      _ => amount,
    };
  }

  test('every catalogue arm writes its default in the field\'s own unit', () {
    final wrong = <String, String>{};
    for (final MapEntry(key: id, value: entry) in catalogue.entries) {
      final fields = effectFieldText(
        id,
        amountMilli: entry.$1,
        radiusMilli: entry.$2,
        levels: entry.$3,
      );
      expect(fields, isNotEmpty, reason: '$id must fill at least one field');
      for (final MapEntry(key: field, value: text) in fields.entries) {
        final factor = factors[field];
        expect(
          factor,
          isNotNull,
          reason:
              '$id writes `$field`, which has no read-back factor here: name its '
              'unit before it reaches a person',
        );
        final source = sourceOf(id, field, entry);
        final written = (double.parse(text) * factor!).round();
        if (written != source) {
          wrong['$id.$field'] =
              'field reads "$text" -> $written in the model, '
              'but the catalogue says $source';
        }
      }
    }
    expect(
      wrong,
      isEmpty,
      reason:
          'these arms write a number in a unit their own field does not read, so '
          'applying the entry draws a different picture than the one the library '
          'named: $wrong',
    );
  });

  test('a gaussian blur from the library reads as pixels, not tenths', () {
    // The defect, stated the way a person met it: the library entry is a 4 px
    // radius, and the field says so.
    expect(
      effectFieldText('gaussian_blur', amountMilli: null, radiusMilli: 4000),
      {'blur': '4'},
      reason:
          'a 4 000 milli-pixel radius is 4 px, and the field is labelled px',
    );
    expect(effectFieldText('sharpen', amountMilli: 1200, radiusMilli: 2000), {
      'sharpen_amount': '120',
      'sharpen_radius': '2',
    });
  });

  test('a glitch from the library writes its distance and its band apart', () {
    // The engine publishes both numbers under their own names, and its schema is
    // the OPPOSITE order from the wire slots the rest of the code reads: the band
    // travels in the amount slot and the distance in the radius slot. An arm that
    // read the slots therefore swapped them, and the swap is invisible because
    // both are legal numbers — a 12 000 milli-pixel displacement and a 250
    // thousandth band would land in each other's field.
    //
    // The named map is what a catalogue pick carries now, so this is the path a
    // person's tap takes.
    // The slots carry the values in SCHEMA order here — displacement first — which
    // is what a caller reading the schema would pass and is the WRONG way round for
    // the wire shape. Only an arm that reads by name answers correctly.
    final fields = effectFieldText(
      'glitch',
      amountMilli: 12000,
      radiusMilli: 250,
      named: const {'distance_milli': 12000, 'band_milli': 250},
    );
    expect(
      fields['glitch_distance'],
      '12',
      reason: 'the displacement is 12 px',
    );
    expect(fields['glitch_band'], '25', reason: 'the band is 25 per cent');

    // And when no names are given the slots still work, because a saved look
    // records what the catalogue published rather than the names.
    final fromSlots = effectFieldText(
      'glitch',
      amountMilli: 250,
      radiusMilli: 12000,
    );
    expect(fromSlots['glitch_distance'], '12');
    expect(fromSlots['glitch_band'], '25');
  });

  test('a motion blur writes the angle in degrees from the name it publishes', () {
    // `angle_milli_degrees` is a NAME the schema publishes; the radius slot is
    // where it happens to travel. Reading the slot and dividing by 1 000 gave
    // degrees, which is right — but only because nothing renamed the field.
    final fields = effectFieldText(
      'motion_blur',
      amountMilli: 5000,
      radiusMilli: 45000,
      named: const {'distance_milli': 5000, 'angle_milli_degrees': 45000},
    );
    expect(fields['motion_blur_distance'], '5');
    expect(fields['motion_blur_angle'], '45');
  });

  test('an entry the panel does not fill is reported, not guessed', () {
    // A transition entry lives in the same catalogue and has no field of its
    // own; the mapper says so rather than writing a number into whatever field
    // came first.
    expect(effectFieldText('iris_circle_transition'), isEmpty);
    expect(effectFieldText('nonsense'), isEmpty);
  });
}

bool _isRadiusField(String field) => const {
  'blur',
  'sharpen_radius',
  'glow_radius',
  'clarity_radius',
  'pixelate_size',
}.contains(field);
