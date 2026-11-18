import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/screens/inspector_audio_validation.dart';

void main() {
  group('reverb round trip', reverbRoundTripTests);
  group('chorus round trip', chorusRoundTripTests);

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
    expect(const ProjectTimelineVoiceEnhance(humHz: 50).summary, 'hum 50 Hz');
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

/// A room survives the panel's round trip, and an off room stores nothing.
///
/// The same two promises the voice enhancement makes, for the same reason: the panel
/// states a value and that statement IS the write, so a null has to mean "the clip is
/// dry" rather than "the clip has a room at 0 % mix".
void reverbRoundTripTests() {
  test('a room survives the panel round trip', () {
    const reverb = ProjectTimelineReverb(
      decayMilliseconds: 1800,
      mixHundredths: 3500,
      sizeHundredths: 7000,
      dampingHundredths: 5000,
    );
    final settings = audioSettingsFromTexts(
      gain: '0',
      pan: '0',
      fadeIn: '0',
      fadeOut: '0',
      reduction: '0',
      reverb: reverb,
    );
    expect(settings, isNotNull);
    expect(settings!.reverb?.decayMilliseconds, 1800);
    expect(settings.reverb?.mixHundredths, 3500);
    expect(settings.reverb?.sizeHundredths, 7000);
    expect(settings.reverb?.dampingHundredths, 5000);
  });

  test('a room that is off is stored as nothing', () {
    final settings = audioSettingsFromTexts(
      gain: '0',
      pan: '0',
      fadeIn: '0',
      fadeOut: '0',
      reduction: '0',
    );
    expect(settings, isNotNull);
    expect(
      settings!.reverb,
      isNull,
      reason: 'a clip nobody gave a room to must stay dry',
    );
  });

  test('a room states what it does rather than naming a preset', () {
    const reverb = ProjectTimelineReverb(
      decayMilliseconds: 1500,
      mixHundredths: 2500,
      sizeHundredths: 6000,
    );
    expect(reverb.summary, 'decay 1.5s · mix 25% · size 60%');
    expect(
      const ProjectTimelineReverb(mixHundredths: 0).summary,
      'dry',
      reason:
          'a silent room must say so rather than reporting 0 % of everything',
    );
  });

  test('copying a room leaves the fields it did not name alone', () {
    const reverb = ProjectTimelineReverb(
      decayMilliseconds: 1200,
      mixHundredths: 2000,
      sizeHundredths: 5000,
      dampingHundredths: 4000,
    );
    final changed = reverb.copyWith(mixHundredths: 6000);
    expect(changed.mixHundredths, 6000);
    expect(changed.decayMilliseconds, 1200);
    expect(changed.sizeHundredths, 5000);
    expect(changed.dampingHundredths, 4000);
  });
}

/// A chorus survives the panel's round trip, and an off one stores nothing.
void chorusRoundTripTests() {
  test('a chorus survives the panel round trip', () {
    const chorus = ProjectTimelineChorus(
      rateMillihertz: 1500,
      depthHundredthsMs: 2500,
      mixHundredths: 4000,
      voices: 3,
    );
    final settings = audioSettingsFromTexts(
      gain: '0',
      pan: '0',
      fadeIn: '0',
      fadeOut: '0',
      reduction: '0',
      chorus: chorus,
    );
    expect(settings, isNotNull);
    expect(settings!.chorus?.rateMillihertz, 1500);
    expect(settings.chorus?.depthHundredthsMs, 2500);
    expect(settings.chorus?.mixHundredths, 4000);
    expect(settings.chorus?.voices, 3);
  });

  test('a chorus that is off is stored as nothing', () {
    final settings = audioSettingsFromTexts(
      gain: '0',
      pan: '0',
      fadeIn: '0',
      fadeOut: '0',
      reduction: '0',
    );
    expect(settings, isNotNull);
    expect(
      settings!.chorus,
      isNull,
      reason: 'a clip nobody doubled must stay dry',
    );
  });

  test('a chorus states its voices, rate and depth rather than a preset name', () {
    const chorus = ProjectTimelineChorus(
      rateMillihertz: 800,
      depthHundredthsMs: 1500,
      mixHundredths: 3000,
      voices: 2,
    );
    // A depth is hundredths of a millisecond, so 1 500 is 15 ms, not 1.5 s.
    expect(chorus.summary, '2× at 0.80Hz · depth 15.0ms · mix 30%');
    expect(
      const ProjectTimelineChorus(mixHundredths: 0).summary,
      'dry',
      reason:
          'a silent chorus must say so rather than reporting 0 % of everything',
    );
  });

  test('copying a chorus leaves the fields it did not name alone', () {
    const chorus = ProjectTimelineChorus(
      rateMillihertz: 800,
      depthHundredthsMs: 1500,
      mixHundredths: 3000,
      voices: 2,
    );
    final changed = chorus.copyWith(mixHundredths: 6000);
    expect(changed.mixHundredths, 6000);
    expect(changed.rateMillihertz, 800);
    expect(changed.depthHundredthsMs, 1500);
    expect(changed.voices, 2);
  });
}
