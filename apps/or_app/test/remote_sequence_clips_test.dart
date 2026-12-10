// A sequence edit is the wrapper command, not the root verb with an extra key.
//
// Measured on 2026-12-10 from `crates/or_app_bridge/src/api/timeline.rs:2973`: a scoped
// edit walks through `timeline.sequences.command`, whose arguments are
// `{"sequence_id": …, "command": {"command_id": …, "arguments": {…}}}`. The inner command
// keeps its own id and its own arguments, the sequence is named once outside them, and the
// wrapper carries the inner command's `schema_version`. These lanes pin that shape for all
// nine verbs, because a page that sent the inner command directly would edit the ROOT
// timeline — the same arguments, the wrong sequence.
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_gateway.dart'
    show ProjectRationalTime, ProjectTimelineTrackKind;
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
        'command_id': 'timeline.sequences.command',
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

Map<String, Object?> _arguments(Map<String, Object?> sent) =>
    _request(sent)['arguments']! as Map<String, Object?>;

Map<String, Object?> _inner(Map<String, Object?> sent) =>
    _arguments(sent)['command']! as Map<String, Object?>;

void main() {
  test('every sequence verb is the wrapper, with the inner id inside it', () async {
    final host = _Host();
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');
    final current = await gateway.summary(session);
    final time = ProjectRationalTime(BigInt.from(3), BigInt.from(2).toInt());

    await gateway.moveSequenceClip(
      session,
      current,
      sequenceId: 'sequence-3',
      clipId: 'clip-7',
      trackId: 'track-2',
      timelineStart: time,
    );
    await gateway.removeSequenceClip(
      session,
      current,
      sequenceId: 'sequence-3',
      clipId: 'clip-7',
    );
    await gateway.rippleDeleteSequenceClip(
      session,
      current,
      sequenceId: 'sequence-3',
      clipId: 'clip-7',
    );
    await gateway.trimSequenceClip(
      session,
      current,
      sequenceId: 'sequence-3',
      clipId: 'clip-7',
      edge: 'end',
      timelineTime: time,
      ripple: false,
    );
    await gateway.splitSequenceClip(
      session,
      current,
      sequenceId: 'sequence-3',
      clipId: 'clip-7',
      timelineTime: time,
    );
    await gateway.slipSequenceClip(
      session,
      current,
      sequenceId: 'sequence-3',
      clipId: 'clip-7',
      delta: time,
    );
    await gateway.rollSequenceClip(
      session,
      current,
      sequenceId: 'sequence-3',
      clipId: 'clip-7',
      delta: time,
    );
    await gateway.slideSequenceClip(
      session,
      current,
      sequenceId: 'sequence-3',
      clipId: 'clip-7',
      delta: time,
    );

    expect(
      [for (final sent in host.commands) _request(sent)['command_id']],
      List.filled(8, 'timeline.sequences.command'),
      reason:
          'the wrapper is the door; the root ids would edit the root timeline',
    );
    for (final sent in host.commands) {
      expect(_arguments(sent)['sequence_id'], 'sequence-3');
      expect(
        _request(sent)['schema_version'],
        1,
        reason: 'the wrapper carries the inner command\'s version',
      );
    }
    expect(
      [for (final sent in host.commands) _inner(sent)['command_id']],
      [
        'timeline.clip.move',
        'timeline.clip.delete',
        'timeline.clip.ripple_delete',
        'timeline.clip.trim',
        'timeline.clip.split',
        'timeline.clip.slip',
        'timeline.clip.roll',
        'timeline.clip.slide',
      ],
    );

    final inner = [for (final sent in host.commands) _inner(sent)['arguments']];
    expect(inner[0], {
      'clip_id': 'clip-7',
      'track_id': 'track-2',
      'timeline_start': {'numerator': 3, 'denominator': 2},
    });
    expect(inner[1], {'clip_id': 'clip-7'});
    expect(inner[2], {'clip_id': 'clip-7'});
    expect(inner[3], {
      'clip_id': 'clip-7',
      'edge': 'end',
      'timeline_time': {'numerator': 3, 'denominator': 2},
    }, reason: 'a ripple that is off travels as an absent key, not as false');
    final split = inner[4]! as Map<String, Object?>;
    expect(
      split['new_clip_id'],
      matches(
        RegExp(
          r'^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$',
        ),
      ),
      reason: 'the page names the second half, and the name is a v4 id',
    );
    expect(split['timeline_time'], {'numerator': 3, 'denominator': 2});
    for (final delta in inner.sublist(5)) {
      expect(delta, {
        'clip_id': 'clip-7',
        'delta': {'numerator': 3, 'denominator': 2},
      });
    }
  });

  test('a ripple that is on travels as true', () async {
    final host = _Host();
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');
    final current = await gateway.summary(session);

    await gateway.trimSequenceClip(
      session,
      current,
      sequenceId: 'sequence-3',
      clipId: 'clip-7',
      edge: 'start',
      timelineTime: ProjectRationalTime(BigInt.one, 1),
      ripple: true,
    );

    expect(_inner(host.commands.single)['arguments'], {
      'clip_id': 'clip-7',
      'edge': 'start',
      'timeline_time': {'numerator': 1, 'denominator': 1},
      'ripple': true,
    });
  });

  test('a track added inside a sequence is named by the page', () async {
    final host = _Host();
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');
    final current = await gateway.summary(session);

    await gateway.addSequenceTrack(
      session,
      current,
      sequenceId: 'sequence-3',
      kind: ProjectTimelineTrackKind.audio,
    );
    await gateway.moveSequenceTrack(
      session,
      current,
      sequenceId: 'sequence-3',
      trackId: 'track-2',
      toIndex: 1,
    );
    await gateway.removeSequenceTrack(
      session,
      current,
      sequenceId: 'sequence-3',
      trackId: 'track-2',
    );

    expect(
      [for (final sent in host.commands) _inner(sent)['command_id']],
      ['timeline.track.add', 'timeline.track.move', 'timeline.track.remove'],
    );
    final add = _inner(host.commands[0])['arguments']! as Map<String, Object?>;
    expect(add['kind'], 'audio');
    expect(
      add['track_id'],
      matches(
        RegExp(
          r'^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$',
        ),
      ),
      reason: 'the page names the track it just asked for',
    );
    expect(_inner(host.commands[1])['arguments'], {
      'track_id': 'track-2',
      'to_index': 1,
    });
    expect(_inner(host.commands[2])['arguments'], {'track_id': 'track-2'});
  });

  test('a marker inside a sequence carries a v4 id the page made', () async {
    final host = _Host();
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');
    final current = await gateway.summary(session);
    final at = ProjectRationalTime(BigInt.from(5), 1);

    await gateway.addSequenceMarker(
      session,
      current,
      sequenceId: 'sequence-3',
      timelineTime: at,
      label: 'Chapter one',
    );
    await gateway.moveSequenceMarker(
      session,
      current,
      sequenceId: 'sequence-3',
      markerId: 'marker-1',
      timelineTime: at,
    );
    await gateway.renameSequenceMarker(
      session,
      current,
      sequenceId: 'sequence-3',
      markerId: 'marker-1',
      label: 'Chapter two',
    );
    await gateway.deleteSequenceMarker(
      session,
      current,
      sequenceId: 'sequence-3',
      markerId: 'marker-1',
    );

    expect(
      [for (final sent in host.commands) _inner(sent)['command_id']],
      [
        'timeline.marker.add',
        'timeline.marker.move',
        'timeline.marker.rename',
        'timeline.marker.delete',
      ],
    );
    final add = _inner(host.commands[0])['arguments']! as Map<String, Object?>;
    expect(add['label'], 'Chapter one');
    expect(add['timeline_time'], {'numerator': 5, 'denominator': 1});
    expect(
      add['marker_id'],
      matches(
        RegExp(
          r'^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$',
        ),
      ),
      reason: 'a page that never learned the id could not move or rename the marker',
    );
    expect(_inner(host.commands[1])['arguments'], {
      'marker_id': 'marker-1',
      'timeline_time': {'numerator': 5, 'denominator': 1},
    });
    expect(_inner(host.commands[2])['arguments'], {
      'marker_id': 'marker-1',
      'label': 'Chapter two',
    });
    expect(_inner(host.commands[3])['arguments'], {'marker_id': 'marker-1'});
  });

  test('a group move is one command, not one per clip', () async {
    final host = _Host();
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');
    final current = await gateway.summary(session);

    await gateway.moveSequenceClips(
      session,
      current,
      sequenceId: 'sequence-3',
      trackId: 'track-2',
      clipIds: const ['clip-7', 'clip-8'],
      delta: ProjectRationalTime(BigInt.from(1), 2),
    );

    expect(_inner(host.commands.single)['command_id'], 'timeline.clips.move');
    expect(_inner(host.commands.single)['arguments'], {
      'track_id': 'track-2',
      'clip_ids': ['clip-7', 'clip-8'],
      'delta': {'numerator': 1, 'denominator': 2},
    });
  });
}
