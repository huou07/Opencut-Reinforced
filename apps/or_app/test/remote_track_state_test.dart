// The mixer writes, which start from the state the project already holds.
//
// `TrackState` refuses unknown keys and replaces the whole state, so a page that sent
// only the field a control moved would erase the grade, the bus and the share beside it.
// The window's own path reads the track first for exactly this reason, and so does this
// one — over a query, because the page has no file to read.
//
// `test/fixtures/timeline-tracks-graded.json` is not invented: it is the body
// `or timeline tracks --project … --json` printed on 2026-12-10 for a project whose one
// video track carries a brightness grade, a −600 millidecibel fader, a named bus, a
// 40 % send and a pre-fader tap.
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/project/remote_project_gateway.dart';

class _Host implements RemoteProjectTransport {
  _Host(this.result);

  final Map<String, Object?> result;
  final List<Map<String, Object?>> commands = [];

  @override
  Future<Map<String, Object?>> post(
    String path,
    Map<String, Object?> body,
  ) async {
    if (body['kind'] == 'query') {
      return {'kind': 'query', 'result': result};
    }
    commands.add(body);
    return {
      'kind': 'command',
      'result': {'changed': true, 'after_revision': 10},
    };
  }

  @override
  Future<Map<String, Object?>> get(String path) async => {
    'project_id': result['project_id'],
    'project_instance_id': result['project_instance_id'],
    'project_revision': result['project_revision'],
    'name': result['name'],
  };

  @override
  Stream<Map<String, Object?>> events() =>
      const Stream<Map<String, Object?>>.empty();
}

const _track = '3a8f814e-d8c3-4a88-a6b2-4ce27681e1c6';
const _bus = 'fd46dcaa-c74c-45b5-82fa-47d9dc2acc35';

Map<String, Object?> _graded() => jsonDecode(
  File('test/fixtures/timeline-tracks-graded.json').readAsStringSync(),
) as Map<String, Object?>;

Map<String, Object?> _plain() =>
    jsonDecode(File('test/fixtures/timeline-tracks-v2.json').readAsStringSync())
        as Map<String, Object?>;

Future<(RemoteProjectGateway, _Host, ProjectSessionHandle)> _open(
  Map<String, Object?> result,
) async {
  final host = _Host(result);
  final gateway = RemoteProjectGateway(transport: host);
  final session = await gateway.openProject('');
  return (gateway, host, session);
}

Map<String, Object?> _sentState(_Host host) {
  final request = host.commands.single['request']! as Map<String, Object?>;
  final arguments = request['arguments']! as Map<String, Object?>;
  return arguments['state']! as Map<String, Object?>;
}

/// The same helper, used once, so the file has one spelling of "the state we sent".

void main() {
  test(
    'a mute toggle restates the grade, the bus and the tap it read',
    () async {
      final (gateway, host, session) = await _open(_graded());
      final tracks = await gateway.listTimelineTracks(session);
      final now = tracks.items.single.state;
      host.commands.clear();

      await gateway.setTimelineTrackState(
        session,
        await gateway.summary(session),
        trackId: _track,
        state: now.copyWith(muted: true),
      );

      final request = host.commands.single['request']! as Map<String, Object?>;
      expect(request['command_id'], 'timeline.track.set_state');
      final arguments = request['arguments']! as Map<String, Object?>;
      expect(arguments['track_id'], _track);
      final state = _sentState(host);
      expect(state['muted'], isTrue);
      expect(state['effects'], [
        {
          'kind': 'brightness',
          'parameters': {'amount_milli': -200},
        },
      ], reason: 'a fader move must not erase the grade beside it');
      expect(state['gain_millidecibels'], -600);
      expect(state['bus'], _bus, reason: 'the track keeps the bus it fed');
      expect(state['send_basis_points'], 4000);
      expect(state['send_is_pre_fader'], isTrue);
    },
  );

  test('a restated grade is tagged, and its bypass is one bit', () async {
    final (gateway, host, session) = await _open(_graded());
    final now = (await gateway.listTimelineTracks(session)).items.single.state;
    host.commands.clear();

    await gateway.setTimelineTrackState(
      session,
      await gateway.summary(session),
      trackId: _track,
      state: now.copyWith(
        effects: [
          now.effects.single.copyWith(bypassed: true),
          const ProjectTrackEffect(
            id: 'vignette',
            amountMilli: 150,
            parameters: {'amount_milli': 150},
          ),
        ],
      ),
    );

    final state =
        ((host.commands.single['request']!
                    as Map<String, Object?>)['arguments']!
                as Map<String, Object?>)['state']!
            as Map<String, Object?>;
    expect(state['effects'], [
      {
        'kind': 'brightness',
        'parameters': {'amount_milli': -200},
      },
      {
        'kind': 'vignette',
        'parameters': {'amount_milli': 150},
      },
    ]);
    expect(
      state['bypassed'],
      1,
      reason: 'one bit per entry, in the order the stack is drawn, and no stale bits',
    );
  });

  test(
    'a grade the page made up is refused by name, and nothing is sent',
    () async {
      final (gateway, host, session) = await _open(_graded());
      final now = (await gateway.listTimelineTracks(session))
          .items
          .single
          .state;
      host.commands.clear();

      await expectLater(
        gateway.setTimelineTrackState(
          session,
          await gateway.summary(session),
          trackId: _track,
          state: now.copyWith(
            effects: [const ProjectTrackEffect(id: 'glow', amountMilli: 400)],
          ),
        ),
        throwsA(
          isA<ProjectGatewayException>()
              .having((error) => error.code, 'code', 'WEB_EFFECT_NOT_RESTATED')
              .having(
                (error) => error.message,
                'message',
                contains('the page can restate a grade it read'),
              ),
        ),
      );
      expect(
        host.commands,
        isEmpty,
        reason: 'a refused write must not reach the project at all',
      );
    },
  );

  test('a track that leaves its bus drops the share and the tap', () async {
    final (gateway, host, session) = await _open(_graded());
    final now = (await gateway.listTimelineTracks(session)).items.single.state;
    host.commands.clear();

    await gateway.setTimelineTrackState(
      session,
      await gateway.summary(session),
      trackId: _track,
      state: now.copyWith(bus: null, updateBus: true),
    );

    final state =
        ((host.commands.single['request']!
                    as Map<String, Object?>)['arguments']!
                as Map<String, Object?>)['state']!
            as Map<String, Object?>;
    expect(state['bus'], isNull);
    expect(
      state['send_basis_points'],
      0,
      reason: 'a track with no bus has nowhere to send, and a share would be refused',
    );
    expect(state['send_is_pre_fader'], isFalse);
  });

  test('joining a bus without naming a share is all the way in', () async {
    final (gateway, host, session) = await _open(_plain());
    final now = (await gateway.listTimelineTracks(session)).items.single.state;
    host.commands.clear();

    await gateway.setTimelineTrackState(
      session,
      await gateway.summary(session),
      trackId: _track,
      state: now.copyWith(bus: 'b-1', updateBus: true),
    );

    final state =
        ((host.commands.single['request']!
                    as Map<String, Object?>)['arguments']!
                as Map<String, Object?>)['state']!
            as Map<String, Object?>;
    expect(state['bus'], 'b-1');
    expect(
      state['send_basis_points'],
      10000,
      reason: 'a track routed into a group is normally all the way in',
    );
  });
}
