import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/assistant/assistant_stop_sentence.dart';
import 'package:or_app/motion/motion_render_failure.dart';

void main() {
  group('a stopped harness says one thing', () {
    test('an exit with no code names no code', () {
      expect(harnessStoppedSentence(0), 'The harness stopped.');
    });

    test('a nonzero exit states it', () {
      expect(
        harnessStoppedSentence(1),
        'The harness stopped with exit code 1.',
      );
      expect(
        harnessStoppedSentence(-1),
        'The harness stopped with exit code -1.',
      );
    });
  });

  group('a render that never reached the bridge says one thing', () {
    test('the fallback is the shared sentence when no view came back', () {
      expect(motionRenderFailure(null, null), motionRenderFallback);
      expect(motionRenderFallback, 'The motion clip could not be rendered.');
    });

    test('a view message still wins over it', () {
      expect(
        motionRenderFailure(null, 'the renderer said something new'),
        'the renderer said something new',
      );
    });
  });
}
