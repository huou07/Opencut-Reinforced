import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/project/rust_project_gateway.dart';

/// A clip's settings with a pitch stage, everything else at rest.
ProjectTimelineAudioSettings _withPitch(ProjectTimelinePitch pitch) =>
    ProjectTimelineAudioSettings(
      gainMilliDecibels: 0,
      panBasisPoints: 0,
      fadeIn: ProjectRationalTime(BigInt.zero, 1),
      fadeOut: ProjectRationalTime(BigInt.zero, 1),
      noiseReductionDecibels: 0,
      pitch: pitch,
    );

void main() {
  // The flag has to survive BOTH directions of the mapping, and both directions
  // have failed in this codebase before: a field added to the domain type and
  // forgotten in the mapper compiles, runs, and silently reads back as the
  // default. A lane that only checked the write would miss the read, and one that
  // only checked the read would miss the write.
  test('a kept voice survives the round trip to the engine and back', () {
    const asked = ProjectTimelinePitch(
      semitonesHundredths: 1200,
      mixHundredths: 10000,
      preserveFormants: true,
    );
    final view = RustProjectGateway.rustAudioSettings(_withPitch(asked));
    expect(
      view.pitchPreserveFormants,
      isTrue,
      reason: 'the correction must reach the engine view',
    );
    expect(view.pitchPresent, isTrue);
    expect(view.updatePitch, isTrue);

    final read = RustProjectGateway.projectAudioSettings(view);
    expect(
      read.pitch?.preserveFormants,
      isTrue,
      reason: 'and it must come back from the engine view',
    );
    expect(read.pitch?.semitonesHundredths, 1200);
    expect(read.pitch?.mixHundredths, 10000);
  });

  test('an uncorrected shift stays uncorrected in both directions', () {
    const plain = ProjectTimelinePitch(
      semitonesHundredths: -700,
      mixHundredths: 9000,
    );
    final view = RustProjectGateway.rustAudioSettings(_withPitch(plain));
    expect(
      view.pitchPreserveFormants,
      isFalse,
      reason: 'a shift nobody corrected must not claim the correction',
    );
    final read = RustProjectGateway.projectAudioSettings(view);
    expect(read.pitch?.preserveFormants, isFalse);
    expect(
      read.pitch?.summary,
      '-7.00 st · mix 90%',
      reason: 'and its summary must not mention a correction that is not on',
    );
  });

  test('a kept voice says so in the line a person reads', () {
    const kept = ProjectTimelinePitch(
      semitonesHundredths: 1200,
      mixHundredths: 10000,
      preserveFormants: true,
    );
    expect(kept.summary, '+12.00 st · mix 100% · voice kept');
    expect(
      kept.copyWith(preserveFormants: false).summary,
      '+12.00 st · mix 100%',
      reason: 'turning the correction off must take the words with it',
    );
  });
}
