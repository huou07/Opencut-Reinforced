// The clip strip a browser draws, from the host's own answer.
//
// `test/fixtures/timeline-clips-v2.json` is what
// `or timeline clips --project … --track … --json` printed for a project holding one
// half-second media clip on 2026-12-09 — the same `timeline.clips` query with
// `schema_version: 2` that the surface answers.
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/project/remote_project_gateway.dart';

/// The host's answer for a compound clip, as `timeline.clips` writes it:
/// `content.type` names the kind and `content.sequence` names the inner
/// sequence (measured 2026-12-14 on the running host).
Map<String, Object?> _compoundPage() => {
  'project_id': 'project-1',
  'project_instance_id': 'instance-1',
  'project_revision': 40,
  'timeline_clip_page_v2': {
    'track_id': 'shot-track',
    'items': [
      {
        'clip_id': 'clip-shot',
        'content': {'type': 'compound', 'sequence': 'sequence-shot'},
        'timeline_start': {'numerator': 5, 'denominator': 1},
        'timeline_duration': {'numerator': 5, 'denominator': 1},
      },
    ],
    'total_count': 1,
    'offset': 0,
    'limit': 100,
  },
};

class _Host implements RemoteProjectTransport {
  _Host(this.result);

  final Map<String, Object?> result;
  final List<(String, Map<String, Object?>)> sent = [];

  @override
  Future<Map<String, Object?>> post(
    String path,
    Map<String, Object?> body,
  ) async {
    sent.add((path, body));
    return {'kind': 'query', 'result': result};
  }

  @override
  Future<Map<String, Object?>> get(String path) async {
    sent.add((path, const {}));
    return {
      'project_id': result['project_id'],
      'project_instance_id': result['project_instance_id'],
      'project_revision': result['project_revision'],
      'name': result['name'],
    };
  }

  @override
  Stream<Map<String, Object?>> events() =>
      const Stream<Map<String, Object?>>.empty();
}

Map<String, Object?> _fixture() =>
    jsonDecode(File('test/fixtures/timeline-clips-v2.json').readAsStringSync())
        as Map<String, Object?>;

void main() {
  test('the host\'s clip page becomes the window\'s model', () async {
    final fixture = _fixture();
    final gateway = RemoteProjectGateway(transport: _Host(fixture));
    final session = await gateway.openProject('');

    final page = await gateway.listTimelineClips(
      session,
      trackId: '3a8f814e-d8c3-4a88-a6b2-4ce27681e1c6',
      offset: 0,
      limit: 100,
    );

    expect(page.items, hasLength(1));
    final clip = page.items.single;
    expect(clip.clipId, '87524118-74d5-4b94-b8a9-ef2d94d01f29');
    expect(clip.contentKind, ProjectTimelineClipContentKind.media);
    expect(clip.mediaId, '258f10af-4926-4e69-a85d-80578d531aec');
    expect(clip.timelineStart.numerator, BigInt.zero);
    expect(clip.timelineStart.denominator, 1);
    expect(clip.timelineDuration.numerator, BigInt.one);
    expect(clip.timelineDuration.denominator, 2);
    expect(page.totalCount, 1);
    expect(page.trackId, '3a8f814e-d8c3-4a88-a6b2-4ce27681e1c6');
  });

  test('a compound clip keeps the sequence it draws', () async {
    final gateway = RemoteProjectGateway(transport: _Host(_compoundPage()));
    final session = await gateway.openProject('');

    final page = await gateway.listTimelineClips(
      session,
      trackId: 'shot-track',
      offset: 0,
      limit: 100,
    );

    final clip = page.items.single;
    expect(clip.contentKind, ProjectTimelineClipContentKind.compound);
    expect(
      clip.sequenceId,
      'sequence-shot',
      reason:
          'without it the strip\'s drill-in answers "does not name a '
          'sequence" and the browser cannot reach what the clip holds',
    );
  });

  test(
    'the page asks for the track, the window and the version it decodes',
    () async {
      final gateway = RemoteProjectGateway(transport: _Host(_fixture()));
      await gateway.listTimelineClips(
        await gateway.openProject(''),
        trackId: '3a8f814e-d8c3-4a88-a6b2-4ce27681e1c6',
        offset: 25,
        limit: 50,
      );

      final query = _lastQuery(gateway);
      expect(query['query_id'], 'timeline.clips');
      expect(query['schema_version'], 2);
      expect(query['arguments'], {
        'track_id': '3a8f814e-d8c3-4a88-a6b2-4ce27681e1c6',
        'offset': 25,
        'limit': 50,
      });
    },
  );

  test(
    'a clip kind this page does not know is refused, not drawn as media',
    () async {
      final fixture = Map<String, Object?>.of(_fixture());
      final page = Map<String, Object?>.of(
        fixture['timeline_clip_page_v2']! as Map<String, Object?>,
      );
      page['items'] = [
        {
          'clip_id': 'x',
          'content': {'type': 'shader-graph'},
          'timeline_start': {'numerator': 0, 'denominator': 1},
          'timeline_duration': {'numerator': 1, 'denominator': 1},
        },
      ];
      fixture['timeline_clip_page_v2'] = page;
      final gateway = RemoteProjectGateway(transport: _Host(fixture));

      await expectLater(
        gateway.listTimelineClips(
          await gateway.openProject(''),
          trackId: 't',
          offset: 0,
          limit: 10,
        ),
        throwsA(
          isA<ProjectGatewayException>().having(
            (e) => e.code,
            'code',
            'WEB_CLIP_KIND_UNKNOWN',
          ),
        ),
      );
    },
  );
}

Map<String, Object?> _lastQuery(RemoteProjectGateway gateway) =>
    (gateway.transport as _Host).sent
        .where((entry) => entry.$1 == '/api/query')
        .map((entry) => entry.$2['request'])
        .whereType<Map<String, Object?>>()
        .lastWhere((request) => request['query_id'] == 'timeline.clips');
