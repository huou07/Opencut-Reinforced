// The three write verbs the window's header and its shortcuts use, over HTTP.
//
// The command channel is generic (`POST /api/command`), so these lanes pin what the
// page puts in the envelope: the command id, the plain arguments, and the revision it
// last heard. A wrong `expected_project_revision` is refused as stale, which on a page
// would read as "the project moved on" after its own first edit.
import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_gateway.dart'
    show
        ProjectGatewayException,
        ProjectRationalRate,
        ProjectRationalTime,
        ProjectSequenceCanvas,
        ProjectTimelineTrackKind,
        ProjectTimelineTrimEdge;
import 'package:or_app/project/remote_project_gateway.dart';

class _Host implements RemoteProjectTransport {
  _Host({this.refusal});

  /// An answer the host gives instead of a result, which is how a stale edit reads.
  final Map<String, Object?>? refusal;

  final List<Map<String, Object?>> sent = [];
  int revision = 7;

  @override
  Future<Map<String, Object?>> post(
    String path,
    Map<String, Object?> body,
  ) async {
    sent.add(body);
    final refusal = this.refusal;
    if (refusal != null) return Map<String, Object?>.of(refusal);
    final request = body['request']! as Map<String, Object?>;
    revision += 1;
    return {
      'kind': 'command',
      'result': {
        'command_id': request['command_id'],
        'schema_version': 1,
        'project_id': request['project_id'],
        'project_instance_id': request['project_instance_id'],
        'before_revision': revision - 1,
        'after_revision': revision,
        'changed': true,
        'change_set': {'revision': revision},
      },
    };
  }

  @override
  Future<Map<String, Object?>> get(String path) async => {
    'project_id': 'a7f1',
    'project_instance_id': 'b8e2',
    'project_revision': revision,
    'name': 'Fixture',
    'dirty': true,
  };

  @override
  Stream<Map<String, Object?>> events() =>
      const Stream<Map<String, Object?>>.empty();
}

void main() {
  test(
    'a rename is one command at the revision the host last reported',
    () async {
      final host = _Host();
      final gateway = RemoteProjectGateway(transport: host);
      final session = await gateway.openProject('');
      final current = await gateway.summary(session);

      final result = await gateway.rename(session, current, 'Renamed');

      expect(result.succeeded, isTrue);
      expect(host.sent, hasLength(1));
      expect(host.sent.single['kind'], 'command');
      final request = host.sent.single['request']! as Map<String, Object?>;
      expect(request['command_id'], 'project.rename');
      expect(request['schema_version'], 1);
      expect(request['expected_project_revision'], 7);
      expect(request['arguments'], {'name': 'Renamed'});
      expect(
        result.view?.revision,
        BigInt.from(8),
        reason: 'the answer names the revision the command produced',
      );
    },
  );

  test('undo and redo are commands with no arguments at all', () async {
    final host = _Host();
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');
    final current = await gateway.summary(session);

    expect((await gateway.undo(session, current)).succeeded, isTrue);
    expect((await gateway.redo(session, current)).succeeded, isTrue);

    final ids = [
      for (final body in host.sent)
        (body['request']! as Map<String, Object?>)['command_id'],
    ];
    expect(ids, ['history.undo', 'history.redo']);
    final revisions = [
      for (final body in host.sent)
        (body['request']! as Map<String, Object?>)['expected_project_revision'],
    ];
    expect(
      revisions,
      [7, 8],
      reason: 'the second command is written against the first one\'s revision',
    );
    for (final body in host.sent) {
      expect(
        (body['request']! as Map<String, Object?>)['arguments'],
        <String, Object?>{},
      );
    }
  });

  test(
    'a refusal keeps its code, so the one sentence table owns the words',
    () async {
      final host = _Host(
        refusal: {
          'kind': 'error',
          'code': 'PROJECT_CHANGED',
          'message': 'the project moved on',
        },
      );
      final gateway = RemoteProjectGateway(transport: host);
      final session = await gateway.openProject('');
      final current = await gateway.summary(session);

      // Thrown rather than folded into a failed action: the shell's own arm catches
      // it, clears the busy flag and asks `projectErrorMessage` for the sentence the
      // code owns. Carrying the engine's words through `ProjectActionResult` would be
      // a second voice for one code (see `gateway_refusal_surface_test.dart`).
      await expectLater(
        () => gateway.undo(session, current),
        throwsA(
          isA<ProjectGatewayException>()
              .having((error) => error.code, 'code', 'PROJECT_CHANGED')
              .having(
                (error) => error.message,
                'message',
                'the project moved on',
              ),
        ),
      );
    },
  );

  test('the request carries the project ids the handshake read', () async {
    final host = _Host();
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');

    await gateway.rename(session, await gateway.summary(session), 'Renamed');

    final request = host.sent.single['request']! as Map<String, Object?>;
    expect(request['project_id'], 'a7f1');
    expect(request['project_instance_id'], 'b8e2');
    expect(
      jsonEncode(request),
      isNot(contains('null')),
      reason: 'a null in the envelope is refused by the host\'s deny_unknown_fields',
    );
  });

  test(
    'a clip move is the window\'s own command, with an exact time',
    () async {
      final host = _Host();
      final gateway = RemoteProjectGateway(transport: host);
      final session = await gateway.openProject('');
      final current = await gateway.summary(session);

      final result = await gateway.moveTimelineClip(
        session,
        current,
        clipId: 'c-1',
        trackId: 't-1',
        timelineStart: ProjectRationalTime(BigInt.from(9), 2),
      );

      expect(result.succeeded, isTrue);
      final request = host.sent.single['request']! as Map<String, Object?>;
      expect(request['command_id'], 'timeline.clip.move');
      expect(request['arguments'], {
        'clip_id': 'c-1',
        'track_id': 't-1',
        'timeline_start': {'numerator': 9, 'denominator': 2},
      });
      expect(
        (request['arguments']! as Map<String, Object?>).keys.toSet(),
        {'clip_id', 'track_id', 'timeline_start'},
        reason:
            'RationalTimeArguments and the move arguments both deny unknown fields: one '
            'extra key is a refusal, not something ignored',
      );
    },
  );

  test('a group drag is one command with a delta, not one per clip', () async {
    final host = _Host();
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');
    final current = await gateway.summary(session);

    await gateway.moveTimelineClips(
      session,
      current,
      trackId: 't-1',
      clipIds: const ['c-1', 'c-2', 'c-3'],
      delta: ProjectRationalTime(BigInt.from(1), 4),
    );

    expect(
      host.sent,
      hasLength(1),
      reason: 'three clips travelling together is one undo step',
    );
    final request = host.sent.single['request']! as Map<String, Object?>;
    expect(request['command_id'], 'timeline.clips.move');
    expect(request['arguments'], {
      'track_id': 't-1',
      'clip_ids': ['c-1', 'c-2', 'c-3'],
      'delta': {'numerator': 1, 'denominator': 4},
    });
  });

  test('a delete names the clip and nothing else', () async {
    final host = _Host();
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');

    await gateway.deleteTimelineClip(
      session,
      await gateway.summary(session),
      'c-9',
    );

    final request = host.sent.single['request']! as Map<String, Object?>;
    expect(request['command_id'], 'timeline.clip.delete');
    expect(
      request['arguments'],
      {'clip_id': 'c-9'},
      reason:
          'TimelineClipDeleteArguments is clip_id alone, deny_unknown_fields',
    );
  });

  test('a cleared frame rate sends null, not a missing key', () async {
    final host = _Host();
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');
    final current = await gateway.summary(session);

    await gateway.setTimelineSequenceFrameRate(
      session,
      current,
      const ProjectRationalRate(24, 1),
    );
    await gateway.setTimelineSequenceFrameRate(session, current, null);

    final set = host.sent[0]['request']! as Map<String, Object?>;
    expect(set['command_id'], 'timeline.sequence.set_frame_rate');
    expect(set['arguments'], {
      'sequence_frame_rate': {'numerator': 24, 'denominator': 1},
    });

    final cleared = host.sent[1]['request']! as Map<String, Object?>;
    expect(
      (cleared['arguments']! as Map<String, Object?>).containsKey(
        'sequence_frame_rate',
      ),
      isTrue,
      reason:
          'the outer Option in TimelineSequenceSetFrameRateArguments reads key '
          'presence, so a cleared control must still send the key, as null',
    );
    expect(
      (cleared['arguments']! as Map<String, Object?>)['sequence_frame_rate'],
      isNull,
    );
  });

  test('a cleared canvas sends null under the same key', () async {
    final host = _Host();
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');
    final current = await gateway.summary(session);

    await gateway.setTimelineSequenceCanvas(
      session,
      current,
      const ProjectSequenceCanvas(1920, 1080),
    );
    await gateway.setTimelineSequenceCanvas(session, current, null);

    final set = host.sent[0]['request']! as Map<String, Object?>;
    expect(set['command_id'], 'timeline.sequence.set_canvas');
    expect(set['arguments'], {
      'sequence_canvas': {'width': 1920, 'height': 1080},
    });

    final cleared = host.sent[1]['request']! as Map<String, Object?>;
    final arguments = cleared['arguments']! as Map<String, Object?>;
    expect(arguments.containsKey('sequence_canvas'), isTrue);
    expect(arguments['sequence_canvas'], isNull);
  });

  test('a shutter is a number of ten-thousandths, and the master is one stage', () async {
    final host = _Host();
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');
    final current = await gateway.summary(session);

    await gateway.setTimelineSequenceShutter(session, current, 5000);
    await gateway.setTimelineMaster(
      session,
      current,
      gainMillidecibels: -300,
      ceilingMillidecibels: null,
    );

    final shutter = host.sent[0]['request']! as Map<String, Object?>;
    expect(shutter['command_id'], 'timeline.sequence.set_shutter');
    expect(shutter['arguments'], {'fraction_basis_points': 5000});

    final master = host.sent[1]['request']! as Map<String, Object?>;
    expect(master['command_id'], 'timeline.master.set');
    expect(
      master['arguments'],
      {
        'master': {'gain_millidecibels': -300, 'ceiling_millidecibels': null},
      },
      reason:
          'null is "no limiter", which is a different mix from a ceiling of 0',
    );
  });

  test('a time goes on the wire as a number JSON can carry', () async {
    // A `ProjectRationalTime` numerator is a `BigInt`, and `dart:convert` refuses one:
    // every lane that only inspects the map passed while the page would have thrown
    // `JsonUnsupportedObjectError` at send time. This is the same body a command builds,
    // encoded the way the transport encodes it.
    final host = _Host();
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');
    final current = await gateway.summary(session);

    await gateway.trimTimelineClip(
      session,
      current,
      clipId: 'c-1',
      edge: ProjectTimelineTrimEdge.start,
      timelineTime: ProjectRationalTime(BigInt.from(5), 2),
    );

    final body = host.sent.single['request']! as Map<String, Object?>;
    expect(
      () => jsonEncode(body),
      returnsNormally,
      reason:
          'the transport encodes the whole body, a BigInt would throw there',
    );
    final arguments = body['arguments']! as Map<String, Object?>;
    final time = arguments['timeline_time']! as Map<String, Object?>;
    expect(time['numerator'], 5);
    expect(
      time['numerator'],
      isA<int>(),
      reason: 'the number reaches the wire as an int, not as a BigInt',
    );
  });

  test('a moved marker keeps its id and sends only a new time', () async {
    final host = _Host();
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');
    final current = await gateway.summary(session);

    await gateway.moveTimelineMarker(
      session,
      current,
      markerId: 'm-1',
      timelineTime: ProjectRationalTime(BigInt.from(7), 1),
    );

    final request = host.sent.single['request']! as Map<String, Object?>;
    expect(request['command_id'], 'timeline.marker.move');
    expect(request['arguments'], {
      'marker_id': 'm-1',
      'timeline_time': {'numerator': 7, 'denominator': 1},
    }, reason: 'a move names where the marker lands, not what it says');
  });

  test('an added track carries a v4 id and schema 2', () async {
    final host = _Host();
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');
    final current = await gateway.summary(session);

    await gateway.addTimelineTrack(
      session,
      current,
      ProjectTimelineTrackKind.audio,
    );

    final request = host.sent.single['request']! as Map<String, Object?>;
    expect(request['command_id'], 'timeline.track.add');
    expect(
      request['schema_version'],
      2,
      reason: 'schema 1 of this command predates the track state that arrived with it',
    );
    final arguments = request['arguments']! as Map<String, Object?>;
    expect(
      arguments['kind'],
      'audio',
      reason: 'TrackKind is lowercase on the wire',
    );
    expect(
      arguments['track_id'],
      matches(
        RegExp(
          r'^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$',
        ),
      ),
      reason: 'the engine validates version 4 and refuses anything else',
    );
    expect(arguments.keys, unorderedEquals(['track_id', 'kind']));
  });

  test('a removal names the track, and a move names where it lands', () async {
    final host = _Host();
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');
    final current = await gateway.summary(session);

    await gateway.removeTimelineTrack(session, current, 't-1');
    await gateway.moveTimelineTrack(
      session,
      current,
      trackId: 't-1',
      toIndex: 2,
    );

    final removed = host.sent[0]['request']! as Map<String, Object?>;
    expect(removed['command_id'], 'timeline.track.remove');
    expect(removed['arguments'], {'track_id': 't-1'});

    final moved = host.sent[1]['request']! as Map<String, Object?>;
    expect(moved['command_id'], 'timeline.track.move');
    expect(moved['arguments'], {
      'track_id': 't-1',
      'to_index': 2,
    }, reason: 'a track moves by index; its clips move with it');
  });

  test('a link leaves the group id to the core, and says which way', () async {
    final host = _Host();
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');
    final current = await gateway.summary(session);

    await gateway.linkTimelineClips(session, current, clipIds: ['c-1', 'c-2']);
    await gateway.linkTimelineClips(
      session,
      current,
      clipIds: ['c-1'],
      unlink: true,
    );

    final linked = host.sent[0]['request']! as Map<String, Object?>;
    expect(linked['command_id'], 'timeline.clips.link');
    expect(
      linked['arguments'],
      {
        'clip_ids': ['c-1', 'c-2'],
        'unlink': false,
      },
      reason:
          'TimelineClipsLinkArguments mints the group when `link` is absent, so the page '
          'must not send one',
    );

    final unlinked = host.sent[1]['request']! as Map<String, Object?>;
    expect(unlinked['arguments'], {
      'clip_ids': ['c-1'],
      'unlink': true,
    }, reason: 'unlinking clears the whole group the named clips belong to');
  });

  test('a trim says which edge, when, and only ripples when asked', () async {
    final host = _Host();
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');
    final current = await gateway.summary(session);

    await gateway.trimTimelineClip(
      session,
      current,
      clipId: 'c-1',
      edge: ProjectTimelineTrimEdge.end,
      timelineTime: ProjectRationalTime(BigInt.from(5), 2),
    );
    await gateway.trimTimelineClip(
      session,
      current,
      clipId: 'c-1',
      edge: ProjectTimelineTrimEdge.start,
      timelineTime: ProjectRationalTime(BigInt.from(1), 2),
      ripple: true,
    );

    final plain = host.sent[0]['request']! as Map<String, Object?>;
    expect(plain['command_id'], 'timeline.clip.trim');
    expect(plain['arguments'], {
      'clip_id': 'c-1',
      'edge': 'end',
      'timeline_time': {'numerator': 5, 'denominator': 2},
    }, reason: 'an absent ripple is the plain trim');

    final rippled = host.sent[1]['request']! as Map<String, Object?>;
    expect(rippled['arguments'], {
      'clip_id': 'c-1',
      'edge': 'start',
      'timeline_time': {'numerator': 1, 'denominator': 2},
      'ripple': true,
    });
  });

  test(
    'a split carries a fresh version 4 clip id for the second half',
    () async {
      final host = _Host();
      final gateway = RemoteProjectGateway(transport: host);
      final session = await gateway.openProject('');

      await gateway.splitTimelineClip(
        session,
        await gateway.summary(session),
        clipId: 'c-1',
        timelineTime: ProjectRationalTime(BigInt.from(3), 1),
      );

      final request = host.sent.single['request']! as Map<String, Object?>;
      expect(request['command_id'], 'timeline.clip.split');
      final arguments = request['arguments']! as Map<String, Object?>;
      expect(
        arguments['clip_id'],
        'c-1',
        reason: 'the clip that is split keeps its id',
      );
      expect(
        RegExp(
          r'^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$',
        ).hasMatch(arguments['new_clip_id']! as String),
        isTrue,
        reason:
            'the core validates v4, so a generator that forgot the nibble would make every '
            'split INVALID_CLIP_ID at runtime',
      );
      expect(arguments['timeline_time'], {'numerator': 3, 'denominator': 1});
      expect(arguments.keys.toSet(), {
        'clip_id',
        'new_clip_id',
        'timeline_time',
      }, reason: 'TimelineClipSplitArguments denies unknown fields');
    },
  );

  test('the three marker verbs: one generated id, one label, one removal', () async {
    final host = _Host();
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');
    final current = await gateway.summary(session);

    await gateway.addTimelineMarker(
      session,
      current,
      timelineTime: ProjectRationalTime(BigInt.from(7), 2),
      label: 'Chorus',
    );
    await gateway.renameTimelineMarker(
      session,
      current,
      markerId: 'm-1',
      label: 'Bridge',
    );
    await gateway.deleteTimelineMarker(session, current, 'm-1');

    final ids = [
      for (final body in host.sent)
        (body['request']! as Map<String, Object?>)['command_id'],
    ];
    expect(ids, [
      'timeline.marker.add',
      'timeline.marker.rename',
      'timeline.marker.delete',
    ]);

    final added = host.sent[0]['request']! as Map<String, Object?>;
    final addArguments = added['arguments']! as Map<String, Object?>;
    expect(
      RegExp(
        r'^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$',
      ).hasMatch(addArguments['marker_id']! as String),
      isTrue,
      reason:
          'the core validates a marker id the same way it validates a clip id',
    );
    expect(addArguments['label'], 'Chorus');
    expect(addArguments['timeline_time'], {'numerator': 7, 'denominator': 2});

    final renamed = host.sent[1]['request']! as Map<String, Object?>;
    expect(renamed['arguments'], {'marker_id': 'm-1', 'label': 'Bridge'});
    final deleted = host.sent[2]['request']! as Map<String, Object?>;
    expect(deleted['arguments'], {'marker_id': 'm-1'});
  });
}
