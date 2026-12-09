// The timeline's two destructive-ish verbs on the page: a duck and a ripple delete.
//
// Both are narrow commands rather than whole-document restatements: the engine reads the
// clip from the project, so the page sends an id (and, for a duck, the amount and the
// voice track). The lanes pin the command id, the envelope, and the one conversion the
// window also does — decibels to millidecibels — because a duck that reached the host as
// decibels would be a thousand times too deep.
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_gateway.dart' show ProjectRationalTime;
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
        'command_id': 'timeline.clip.duck',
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

Map<String, Object?> _arguments(Map<String, Object?> sent) =>
    (sent['request']! as Map<String, Object?>)['arguments']!
        as Map<String, Object?>;

String _commandId(Map<String, Object?> sent) =>
    (sent['request']! as Map<String, Object?>)['command_id']! as String;

void main() {
  test('a duck sends millidecibels, the number the command takes', () async {
    final host = _Host();
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');
    final current = await gateway.summary(session);

    await gateway.duckTimelineClip(
      session,
      current,
      trackId: 'music-track',
      clipId: 'music-clip',
      voiceTrackId: 'voice-track',
      duckDecibels: -12,
    );

    final sent = host.commands.single;
    expect(_commandId(sent), 'timeline.clip.duck');
    expect(_arguments(sent), {
      'track_id': 'music-track',
      'clip_id': 'music-clip',
      'voice_track_id': 'voice-track',
      'duck_millidecibels': -12000,
    }, reason: 'the window multiplies by 1000 here, so the page must too');
  });

  test('a ripple delete sends one id and nothing else', () async {
    final host = _Host();
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');
    final current = await gateway.summary(session);

    await gateway.rippleDeleteTimelineClip(session, current, 'clip-7');

    final sent = host.commands.single;
    expect(_commandId(sent), 'timeline.clip.ripple_delete');
    expect(_arguments(sent), {'clip_id': 'clip-7'});
  });

  test(
    'the second write expects the revision the first one produced',
    () async {
      final host = _Host();
      final gateway = RemoteProjectGateway(transport: host);
      final session = await gateway.openProject('');
      final current = await gateway.summary(session);

      await gateway.rippleDeleteTimelineClip(session, current, 'clip-7');
      await gateway.rippleDeleteTimelineClip(session, current, 'clip-7');

      final revisions = [
        for (final sent in host.commands)
          (sent['request']!
              as Map<String, Object?>)['expected_project_revision'],
      ];
      expect(
        revisions,
        [7, 8],
        reason:
            'the page follows the host\'s revision rather than the one it drew',
      );
    },
  );

  test('the three trim verbs send one id and one signed time', () async {
    final host = _Host();
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');
    final current = await gateway.summary(session);
    final delta = ProjectRationalTime(BigInt.from(-3), 2);

    await gateway.slipTimelineClip(
      session,
      current,
      clipId: 'clip-7',
      delta: delta,
    );
    await gateway.rollTimelineClip(
      session,
      current,
      clipId: 'clip-7',
      delta: delta,
    );
    await gateway.slideTimelineClip(
      session,
      current,
      clipId: 'clip-7',
      delta: delta,
    );

    expect(
      [for (final sent in host.commands) _commandId(sent)],
      ['timeline.clip.slip', 'timeline.clip.roll', 'timeline.clip.slide'],
    );
    for (final sent in host.commands) {
      expect(
        _arguments(sent),
        {
          'clip_id': 'clip-7',
          'delta': {'numerator': -3, 'denominator': 2},
        },
        reason:
            'a signed time goes on the wire as numbers, as JSON writes them',
      );
    }
  });
}
