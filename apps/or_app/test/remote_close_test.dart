// Closing the project from the page.
//
// The host owns the decision: `POST /api/close` refuses a dirty project unless the caller
// permits the loss (`WEB_UNSAVED_CHANGES`), and answers `WEB_SESSION_CLOSING` to a second close
// (`crates/or_web/src/server.rs:605`, proven from the Rust side by
// `crates/or_web/tests/server.rs::closing_a_dirty_project_is_refused_until_the_caller_permits_the_loss`).
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_gateway.dart'
    show ProjectGatewayException;
import 'package:or_app/project/remote_project_gateway.dart';

class _Host implements RemoteProjectTransport {
  _Host(this.answer);

  final Map<String, Object?> answer;
  final List<Map<String, Object?>> posts = [];

  @override
  Future<Map<String, Object?>> get(String path) async => const {
    'project_id': 'a7f1',
    'project_instance_id': 'b8e2',
    'project_revision': 7,
    'name': 'Fixture',
    'dirty': true,
  };

  @override
  Future<Map<String, Object?>> post(
    String path,
    Map<String, Object?> body,
  ) async {
    posts.add(Map<String, Object?>.from(body));
    return answer;
  }

  @override
  Stream<Map<String, Object?>> events() =>
      const Stream<Map<String, Object?>>.empty();
}

void main() {
  test('closing asks the host, and sends the flags it was given', () async {
    final host = _Host(const {'closed': true});
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');

    await gateway.close(
      session,
      discardUnsaved: true,
      discardRecoveryCheckpoint: true,
    );

    expect(host.posts.single, {
      'discard_unsaved': true,
      'discard_recovery_checkpoint': true,
      'project_id': 'a7f1',
      'project_instance_id': 'b8e2',
    });
  });

  test('a refusal keeps the project open and names the reason', () async {
    final host = _Host(const {
      'code': 'WEB_UNSAVED_CHANGES',
      'message': 'The project has unsaved changes.',
    });
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');

    await expectLater(
      () => gateway.close(session, discardUnsaved: false),
      throwsA(
        isA<ProjectGatewayException>()
            .having((error) => error.code, 'code', 'WEB_UNSAVED_CHANGES')
            .having(
              (error) => error.message,
              'message',
              'The project has unsaved changes.',
            ),
      ),
    );
    expect(
      host.posts.single['discard_unsaved'],
      isFalse,
      reason: 'the page asked to keep the work, not to lose it',
    );
  });

  test(
    'closing before attaching reads the session first, as every verb does',
    () async {
      final host = _Host(const {'closed': true});
      final gateway = RemoteProjectGateway(transport: host);
      final session = await gateway.openProject('');

      await gateway.close(session, discardUnsaved: false);

      expect(host.posts, hasLength(1));
    },
  );
}
