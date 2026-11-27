import 'package:flutter_test/flutter_test.dart';

import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/project/project_error_message.dart';

ProjectGatewayException _error(String code, [String message = '']) =>
    ProjectGatewayException(code, message);

void main() {
  test('known codes name the next step', () {
    expect(
      projectErrorMessage(_error('DESTINATION_EXISTS')),
      contains('Choose another name'),
    );
    expect(
      projectErrorMessage(_error('PROJECT_FILE_CHANGED')),
      contains('save was blocked'),
    );
    expect(
      projectErrorMessage(_error('RECOVERY_REQUIRED')),
      contains('explicit recovery'),
    );
    // The save now outlasts a locked destination for seconds, so the sentence
    // has to name the lock and the next step rather than "access is denied".
    final busy = projectErrorMessage(_error('DESTINATION_BUSY'));
    expect(busy, contains('locked by another program'));
    expect(busy, contains('save again'));
    expect(
      projectErrorMessage(_error('LOCAL_IPC_ERROR', 'bridge exited')),
      contains('bridge exited'),
    );
  });

  test('one code has one sentence, whoever asks', () {
    // `PROJECT_FILE_CHANGED` used to read "…was blocked" here and "…was blocked
    // to protect those changes" in the shell's own branch, so the same refusal
    // said two things depending on which button produced it. Pinning the reason
    // is what keeps the longer, more useful sentence the one that ships.
    final changed = projectErrorMessage(_error('PROJECT_FILE_CHANGED'));
    expect(changed, contains('to protect those changes'));
    expect(
      changed,
      isNot(endsWith('The save was blocked.')),
      reason: 'the shorter wording must not come back',
    );
  });

  test('an unknown code keeps the gateway message', () {
    expect(
      projectErrorMessage(_error('SOMETHING_ELSE', 'The media probe failed.')),
      'The media probe failed.',
    );
  });

  test('a composition refusal names the move, not the file it could not reach', () {
    // Every code the bridge can answer a composition call with. The failure this
    // pins: the panel dropped the exception entirely, so all five reached nobody;
    // now each must read as a step a person can take, and none may fall through to
    // the engine's own wording (which names paths and internal states).
    const codes = [
      'COMPOSITION_NOT_FOUND',
      'COMPOSITION_LEDGER_UNREADABLE',
      'COMPOSITION_LEDGER_UNWRITABLE',
      'COMPOSITION_RENDER_FAILED',
      'COMPOSITION_SOURCE_UNREADABLE',
    ];
    for (final code in codes) {
      final sentence = projectErrorMessage(_error(code, 'engine text'));
      expect(
        sentence,
        isNot(contains('engine text')),
        reason: '$code must have a sentence of its own, not the engine\'s',
      );
      expect(
        sentence,
        anyOf(
          contains('again'),
          contains('timeline'),
          contains('clip'),
          contains('render'),
          contains('project'),
        ),
        reason:
            '$code must name what the person can do next, and it reads: $sentence',
      );
    }
  });

  test('an asset refusal names what the file is not', () {
    // The five asset and motion codes the window can be handed. Same rule: a person
    // who opened a file must be told what is wrong with it in words, not handed a
    // wire identifier or a path.
    const codes = [
      'ASSET_INVALID_FILE',
      'ASSET_UNKNOWN_KIND',
      'MOTION_ASSET_NOT_SCENE',
      'MOTION_ASSET_EMPTY_SCENE',
      'MOTION_ASSET_INVALID_JSON',
      'MOTION_ASSET_INVALID_VALUE',
    ];
    for (final code in codes) {
      final sentence = projectErrorMessage(_error(code, 'engine text'));
      expect(
        sentence,
        isNot(contains('engine text')),
        reason: '$code must have a sentence of its own, not the engine\'s',
      );
      expect(
        sentence.length,
        greaterThan(20),
        reason: '$code reads: $sentence',
      );
    }
  });

  test('an empty message still says something', () {
    expect(projectErrorMessage(_error('SOMETHING_ELSE')), isNotEmpty);
  });
}
