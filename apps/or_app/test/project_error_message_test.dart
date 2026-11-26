import 'package:flutter_test/flutter_test.dart';

import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/shell/project_error_message.dart';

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

  test('an empty message still says something', () {
    expect(projectErrorMessage(_error('SOMETHING_ELSE')), isNotEmpty);
  });
}
