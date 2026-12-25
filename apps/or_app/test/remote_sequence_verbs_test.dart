// Three ids-only writes: a sequence's rename and removal, and a media removal.
//
// Each of these is a command whose subject is an id the engine resolves: the page never
// restates a sequence (it would have to invent tracks it never read) and never predicts a
// refusal (it does not hold the set of clips that draw a sequence). These lanes pin the
// command ids, the exact arguments, and that a refusal reaches the caller instead of being
// turned into a success.
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_gateway.dart'
    show ProjectGatewayException;
import 'package:or_app/project/remote_project_gateway.dart';

class _Host implements RemoteProjectTransport {
  final List<Map<String, Object?>> commands = [];

  @override
  Future<Map<String, Object?>> get(String path) async => const {
    'project_id': 'a7f1',
    'project_instance_id': 'b8e2',
    'project_revision': 7,
    'name': 'Fixture',
    'dirty': false,
  };

  @override
  Future<Map<String, Object?>> post(
    String path,
    Map<String, Object?> body,
  ) async {
    commands.add(Map<String, Object?>.from(body));
    return const {
      'result': {
        'command_id': 'timeline.sequences.rename',
        'changed': true,
        'before_revision': 7,
        'after_revision': 8,
        'summary': {'project_revision': 8, 'name': 'Fixture', 'dirty': true},
      },
    };
  }

  @override
  Stream<Map<String, Object?>> events() =>
      const Stream<Map<String, Object?>>.empty();
}

Map<String, Object?> _request(Map<String, Object?> sent) =>
    sent['request']! as Map<String, Object?>;

void main() {
  test('a rename sends an id and a name', () async {
    final host = _Host();
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');
    final current = await gateway.summary(session);

    await gateway.renameTimelineSequence(
      session,
      current,
      sequenceId: 'sequence-3',
      name: 'Act two',
    );

    final request = _request(host.commands.single);
    expect(request['command_id'], 'timeline.sequences.rename');
    expect(request['arguments'], {
      'sequence_id': 'sequence-3',
      'name': 'Act two',
    });
  });

  test('a removal sends the id alone', () async {
    final host = _Host();
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');
    final current = await gateway.summary(session);

    await gateway.removeTimelineSequence(
      session,
      current,
      sequenceId: 'sequence-3',
    );
    await gateway.removeMedia(session, current, 'media-9');

    final ids = [
      for (final sent in host.commands) _request(sent)['command_id'],
    ];
    expect(ids, ['timeline.sequences.remove', 'media.remove']);
    expect(_request(host.commands[0])['arguments'], {
      'sequence_id': 'sequence-3',
    });
    expect(_request(host.commands[1])['arguments'], {'media_id': 'media-9'});
  });

  test('a refusal reaches the caller instead of becoming a result', () async {
    final host = _RefusingHost();
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');
    final current = await gateway.summary(session);

    // The transport throws the engine's own code and sentence for a 409 (see `_send` in
    // web_surface_transport.dart), so the only question here is whether this override
    // swallows it. It must not: the set of clips that draw a sequence is not something
    // the page holds, so predicting the refusal would be a guess.
    await expectLater(
      () => gateway.removeTimelineSequence(
        session,
        current,
        sequenceId: 'sequence-3',
      ),
      throwsA(
        isA<ProjectGatewayException>()
            .having((error) => error.code, 'code', 'SEQUENCE_IN_USE')
            .having(
              (error) => error.message,
              'message',
              contains('a clip still draws this sequence'),
            ),
      ),
    );
    expect(host.commands, hasLength(1));
  });
}

/// A host whose command is refused, throwing the way the real transport throws.
class _RefusingHost implements RemoteProjectTransport {
  final List<Map<String, Object?>> commands = [];

  @override
  Future<Map<String, Object?>> get(String path) async => const {
    'project_id': 'a7f1',
    'project_instance_id': 'b8e2',
    'project_revision': 7,
    'name': 'Fixture',
    'dirty': false,
  };

  @override
  Future<Map<String, Object?>> post(
    String path,
    Map<String, Object?> body,
  ) async {
    commands.add(Map<String, Object?>.from(body));
    throw const ProjectGatewayException(
      'SEQUENCE_IN_USE',
      'a clip still draws this sequence',
    );
  }

  @override
  Stream<Map<String, Object?>> events() =>
      const Stream<Map<String, Object?>>.empty();
}
