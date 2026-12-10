// Where a dragged clip would land, asked of the host.
//
// Snapping reads the timeline's own edges and markers, so a page that computed it would need
// the same edges and would disagree the moment one of them moved. The answer says which edge
// it caught — the timeline's zero, a clip's start or end, a marker — because "snapped" alone
// cannot tell a person what they are about to align with. The shapes below are
// `or timeline snap --json`'s, measured on 2026-12-10 (schema 2, `timeline_snap`).
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_gateway.dart'
    show
        ProjectGatewayException,
        ProjectRationalTime,
        ProjectTimelineSnapMovingAnchor,
        ProjectTimelineSnapOperation,
        ProjectTimelineSnapTargetKind;
import 'package:or_app/project/remote_project_gateway.dart';

class _Host implements RemoteProjectTransport {
  _Host({this.snap, this.omitSnap = false});

  final Map<String, Object?>? snap;
  final bool omitSnap;
  final List<Map<String, Object?>> posts = [];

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
    posts.add(Map<String, Object?>.from(body));
    return {
      'result': {
        'project_id': 'a7f1',
        'project_instance_id': 'b8e2',
        'project_revision': 7,
        if (!omitSnap)
          'timeline_snap':
              snap ??
              const {
                'moving_anchor': 'end',
                'raw_target_time': {'numerator': 3, 'denominator': 1},
                'resolved_target_time': {'numerator': 5, 'denominator': 2},
                'snapped': true,
                'target_kind': 'clip_start',
                'target_time': {'numerator': 5, 'denominator': 2},
                'target_clip_id': 'clip-9',
              },
      },
    };
  }

  @override
  Stream<Map<String, Object?>> events() =>
      const Stream<Map<String, Object?>>.empty();
}

void main() {
  test('a snap is a query, and the answer names the edge it caught', () async {
    final host = _Host();
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');
    final current = await gateway.summary(session);

    final snap = await gateway.resolveTimelineSnap(
      session,
      current,
      operation: ProjectTimelineSnapOperation.trimStart,
      clipId: 'clip-7',
      targetTrackId: 'track-2',
      targetTime: ProjectRationalTime(BigInt.from(3), 1),
    );

    final request = host.posts.single['request']! as Map<String, Object?>;
    expect(request['query_id'], 'timeline.snap');
    expect(request['arguments'], {
      'operation': 'trim_start',
      'clip_id': 'clip-7',
      'target_track_id': 'track-2',
      'target_time': {'numerator': 3, 'denominator': 1},
    });
    expect(snap.snapped, isTrue);
    expect(snap.targetKind, ProjectTimelineSnapTargetKind.clipStart);
    expect(snap.movingAnchor, ProjectTimelineSnapMovingAnchor.end);
    expect(snap.rawTargetTime.numerator, BigInt.from(3));
    expect(snap.resolvedTargetTime.numerator, BigInt.from(5));
    expect(snap.resolvedTargetTime.denominator, 2);
    expect(snap.targetClipId, 'clip-9');
    expect(snap.targetMarkerId, isNull);
  });

  test('an unsnapped answer says so rather than naming an edge', () async {
    final host = _Host(
      snap: const {
        'moving_anchor': 'none',
        'raw_target_time': {'numerator': 3, 'denominator': 1},
        'resolved_target_time': {'numerator': 3, 'denominator': 1},
        'snapped': false,
        'target_kind': 'none',
        'target_time': {'numerator': 3, 'denominator': 1},
      },
    );
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');
    final current = await gateway.summary(session);

    final snap = await gateway.resolveTimelineSnap(
      session,
      current,
      operation: ProjectTimelineSnapOperation.move,
      clipId: 'clip-7',
      targetTime: ProjectRationalTime(BigInt.from(3), 1),
    );

    expect(snap.snapped, isFalse);
    expect(snap.targetKind, ProjectTimelineSnapTargetKind.none);
    expect(snap.movingAnchor, ProjectTimelineSnapMovingAnchor.none);
    final args =
        (host.posts.single['request']! as Map<String, Object?>)['arguments']!
            as Map<String, Object?>;
    expect(
      args.containsKey('target_track_id'),
      isFalse,
      reason: 'a move without a target track sends no key, not a null',
    );
  });

  test('an answer with no snap block is refused by name', () async {
    final host = _Host(omitSnap: true);
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');
    final current = await gateway.summary(session);

    await expectLater(
      () => gateway.resolveTimelineSnap(
        session,
        current,
        operation: ProjectTimelineSnapOperation.move,
        clipId: 'clip-7',
        targetTime: ProjectRationalTime(BigInt.one, 1),
      ),
      throwsA(
        isA<ProjectGatewayException>().having(
          (error) => error.code,
          'code',
          'WEB_SNAP_UNREADABLE',
        ),
      ),
    );
  });
}
