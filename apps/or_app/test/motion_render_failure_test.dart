import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/motion/motion_render_failure.dart';

void main() {
  test(
    'a refusal the bridge described as its own code reads as a sentence',
    () {
      expect(
        motionRenderFailure(
          'MOTION_INVALID_JSON',
          'MOTION_INVALID_JSON',
          fallback: 'nothing',
        ),
        contains('not JSON this build understands'),
      );
      expect(
        motionRenderFailure(
          'MOTION_ENCODER_FAILED',
          'MOTION_ENCODER_FAILED',
          fallback: 'nothing',
        ),
        contains('encoder stopped while writing the video'),
      );
    },
  );

  test('a refusal the table does not know keeps the words it came with', () {
    expect(
      motionRenderFailure(
        'MOTION_ENCODER_UNAVAILABLE',
        'The software encoder is unavailable: no ffmpeg',
        fallback: 'nothing',
      ),
      isNot('nothing'),
    );
    expect(
      motionRenderFailure(
        'MOTION_SOMETHING_NEW',
        'the renderer said something new',
        fallback: 'nothing',
      ),
      'the renderer said something new',
    );
  });

  test('a refusal that never reached the bridge uses the fallback', () {
    expect(
      motionRenderFailure(
        null,
        null,
        fallback: 'The motion clip could not be rendered.',
      ),
      'The motion clip could not be rendered.',
    );
    expect(
      motionRenderFailure('MOTION_INVALID_JSON', null, fallback: 'nothing'),
      isNot('nothing'),
      reason: 'a code alone is enough to ask the table',
    );
  });
}
