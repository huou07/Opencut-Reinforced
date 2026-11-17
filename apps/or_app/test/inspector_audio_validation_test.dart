import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/screens/inspector_audio_validation.dart';

void main() {
  test('valid texts become a command payload', () {
    final settings = audioSettingsFromTexts(
      gain: '-6.5',
      pan: '25',
      fadeIn: '0.5',
      fadeOut: '1',
      reduction: '12',
    );
    expect(settings, isNotNull);
    expect(settings!.gainMilliDecibels, -6500);
    expect(settings.panBasisPoints, 2500);
    expect(settings.noiseReductionDecibels, 12);
    // ProjectRationalTime has no value equality; compare the ratvalue.
    expect(
      settings.fadeIn.numerator.toInt() / settings.fadeIn.denominator,
      closeTo(0.5, 1e-9),
    );
    expect(
      settings.fadeOut.numerator.toInt() / settings.fadeOut.denominator,
      closeTo(1.0, 1e-9),
    );
  });

  test('a gain above 24 dB is refused with the spoken message', () {
    final settings = audioSettingsFromTexts(
      gain: '100',
      pan: '0',
      fadeIn: '0',
      fadeOut: '0',
      reduction: '0',
    );
    expect(settings, isNull);
    expect(
      inspectorAudioValidationMessage,
      contains('gain between -96 and 24 dB'),
    );
  });

  test('a pan outside -100..100 is refused', () {
    expect(
      audioSettingsFromTexts(
        gain: '0',
        pan: '200',
        fadeIn: '0',
        fadeOut: '0',
        reduction: '0',
      ),
      isNull,
    );
  });

  test('a fade that is not a time is refused', () {
    expect(
      audioSettingsFromTexts(
        gain: '0',
        pan: '0',
        fadeIn: 'soon',
        fadeOut: '0',
        reduction: '0',
      ),
      isNull,
    );
  });

  test('a noise reduction above 24 dB is refused', () {
    expect(
      audioSettingsFromTexts(
        gain: '0',
        pan: '0',
        fadeIn: '0',
        fadeOut: '0',
        reduction: '40',
      ),
      isNull,
    );
  });

  test('exact rationals are accepted for fades', () {
    final settings = audioSettingsFromTexts(
      gain: '0',
      pan: '0',
      fadeIn: '1/4',
      fadeOut: '1/2',
      reduction: '0',
    );
    expect(settings, isNotNull);
    expect(settings!.fadeIn.numerator, BigInt.from(1));
    expect(settings.fadeIn.denominator, 4);
  });

  test('a voice enhancement survives the panel round trip', () {
    const voice = ProjectTimelineVoiceEnhance(
      humHz: 60,
      deEssHundredths: 75,
      deReverbHundredths: 30,
    );
    final settings = audioSettingsFromTexts(
      gain: '0',
      pan: '0',
      fadeIn: '0',
      fadeOut: '0',
      reduction: '0',
      voiceEnhance: voice,
    );
    expect(settings, isNotNull);
    expect(settings!.voiceEnhance, isNotNull);
    expect(settings.voiceEnhance!.humHz, 60);
    expect(settings.voiceEnhance!.deEssHundredths, 75);
    expect(settings.voiceEnhance!.deReverbHundredths, 30);
  });

  test('a voice enhancement that is off is stored as nothing', () {
    // The panel turns the stage off by passing null, and null must survive as
    // null: an all-zero stage would make every clip pay for four notches and two
    // detectors that change no sample.
    final settings = audioSettingsFromTexts(
      gain: '0',
      pan: '0',
      fadeIn: '0',
      fadeOut: '0',
      reduction: '0',
    );
    expect(settings, isNotNull);
    expect(settings!.voiceEnhance, isNull);
  });

  test('a voice enhancement states what each engaged stage does', () {
    expect(const ProjectTimelineVoiceEnhance().isNone, isTrue);
    expect(
      const ProjectTimelineVoiceEnhance(humHz: 50).summary,
      'hum 50 Hz',
    );
    expect(
      const ProjectTimelineVoiceEnhance(
        humHz: 60,
        deEssHundredths: 40,
        deReverbHundredths: 30,
      ).summary,
      'hum 60 Hz · de-ess 40% · de-reverb 30%',
    );
    expect(const ProjectTimelineVoiceEnhance().summary, 'off');
  });

  test('copying a voice enhancement leaves untouched stages alone', () {
    const voice = ProjectTimelineVoiceEnhance(
      humHz: 50,
      deEssHundredths: 40,
      deReverbHundredths: 30,
    );
    final raised = voice.copyWith(deEssHundredths: 90);
    expect(raised.humHz, 50);
    expect(raised.deEssHundredths, 90);
    expect(raised.deReverbHundredths, 30);
  });
}
