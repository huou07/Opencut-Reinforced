import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/track_effect_fields.dart';

void main() {
  test('every track effect field maps back to the engine wire names', () {
    for (final id in const [
      'brightness',
      'contrast',
      'saturation',
      'vignette',
      'gaussian_blur',
      'exposure',
      'temperature',
      'tint',
      'vibrance',
      'hue_rotate',
      'sharpen',
      'posterize',
      'motion_blur',
      'spin_blur',
      'zoom_blur',
      'glow',
      'grain',
      'shadow_highlight',
      'clarity',
      'pixelate',
      'glitch',
      'edge_detect',
      'sketch',
      'vhs',
    ]) {
      final fields = trackEffectFields(id);
      expect(fields, isNotNull, reason: id);
      final parameters = trackEffectParameters(
        id: id,
        amountMilli: 100,
        radiusMilli: 200,
        levels: 12,
      );
      expect(parameters, isNotNull, reason: id);
      final slots = trackEffectSlots(id, parameters!);
      expect(
        slots.amount == 100 || slots.radius == 200 || slots.levels == 12,
        isTrue,
        reason: '$id did not read back at least one written slot',
      );
      for (final field in fields!) {
        final stored = (field.min * field.factor).round();
        final label = trackEffectFieldText(field, '$stored');
        expect(label, isNotEmpty, reason: '$id/${field.storageName}');
        expect(
          parseTrackEffectField(field, label),
          stored,
          reason: '$id/${field.storageName} round-trip',
        );
      }
    }
  });

  test('glitch and glow keep their transposed flat slots', () {
    final glitch = trackEffectParameters(
      id: 'glitch',
      amountMilli: 120,
      radiusMilli: 3000,
    )!;
    expect(glitch['band_milli'], 120);
    expect(glitch['distance_milli'], 3000);
    expect(trackEffectSlots('glitch', glitch).amount, 120);
    expect(trackEffectSlots('glitch', glitch).radius, 3000);

    final glow = trackEffectParameters(
      id: 'glow',
      amountMilli: 2500,
      radiusMilli: 14000,
    )!;
    expect(glow['amount_basis_points'], 2500);
    expect(glow['radius_milli'], 14000);
    expect(trackEffectSlots('glow', glow).amount, 2500);
    expect(trackEffectSlots('glow', glow).radius, 14000);
  });

  test('an unknown effect does not invent parameters', () {
    expect(trackEffectFields('future_effect'), isNull);
    expect(trackEffectParameters(id: 'future_effect', amountMilli: 10), isNull);
  });

  test('field parsing enforces the published range and units', () {
    final fields = trackEffectFields('glitch')!;
    final band = fields.firstWhere(
      (field) => field.storageName == 'band_milli',
    );
    expect(band.label, 'Band height (%)');
    expect(parseTrackEffectField(band, '12.5'), 125);
    expect(parseTrackEffectField(band, '0'), isNull);
    final distance = fields.firstWhere(
      (field) => field.storageName == 'distance_milli',
    );
    expect(parseTrackEffectField(distance, '3'), 3000);
    expect(trackEffectFieldText(distance, '3000'), '3');
  });
}
