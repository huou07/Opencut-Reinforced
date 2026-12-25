// The browser draws the host's track list from the answer the host actually gives.
//
// `test/fixtures/timeline-tracks-v2.json` is not invented: it is the body
// `or timeline tracks --project … --json` printed for a project with one video track
// on 2026-12-09, which is the same `timeline.tracks` query with `schema_version: 2`
// the surface answers. A renamed or reshaped field breaks this lane instead of
// drawing an empty timeline.
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/project/remote_project_gateway.dart';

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

Map<String, Object?> _fixture() {
  final file = File('test/fixtures/timeline-tracks-v2.json');
  return jsonDecode(file.readAsStringSync()) as Map<String, Object?>;
}

void main() {
  test('the host\'s track list becomes the window\'s model', () async {
    final fixture = _fixture();
    final transport = _Host(fixture);
    final gateway = RemoteProjectGateway(transport: transport);

    final tracks = await gateway.listTimelineTracks(
      await gateway.openProject(''),
    );

    expect(tracks.items, hasLength(1));
    final track = tracks.items.single;
    expect(track.trackId, '3a8f814e-d8c3-4a88-a6b2-4ce27681e1c6');
    expect(track.kind, ProjectTimelineTrackKind.video);
    expect(track.clipCount, 0);
    expect(track.state.locked, isFalse);
    expect(
      track.state.visible,
      isTrue,
      reason: 'a v2 state says visible, not hidden',
    );
    expect(
      track.state.gainMillidecibels,
      0,
      reason: 'the mix fields fall back to defaults',
    );
    expect(tracks.projectRevision, BigInt.from(1));
    expect(tracks.projectId, fixture['project_id']);
  });

  test('a grade the host stored is read back with its parameters', () async {
    final file = File('test/fixtures/timeline-tracks-graded.json');
    final fixture = jsonDecode(file.readAsStringSync()) as Map<String, Object?>;
    final gateway = RemoteProjectGateway(transport: _Host(fixture));

    final track = (await gateway.listTimelineTracks(
      await gateway.openProject(''),
    )).items.single;

    expect(track.state.gainMillidecibels, -600);
    expect(track.state.bus, 'fd46dcaa-c74c-45b5-82fa-47d9dc2acc35');
    expect(track.state.sendBasisPoints, 4000);
    expect(track.state.sendIsPreFader, isTrue);
    final effect = track.state.effects.single;
    expect(effect.id, 'brightness');
    expect(effect.amountMilli, -200);
    expect(
      effect.parameters,
      {'amount_milli': -200},
      reason: 'the engine owns the parameter names, so a write has to hand back what it read',
    );
  });

  test('the query asks for the version the decoder reads', () async {
    final transport = _Host(_fixture());
    final gateway = RemoteProjectGateway(transport: transport);
    await gateway.listTimelineTracks(await gateway.openProject(''));

    final query = transport.sent.firstWhere(
      (entry) => entry.$1 == '/api/query',
    );
    expect(query.$2['request'], {
      'query_id': 'timeline.tracks',
      'schema_version': 2,
      'project_id': '685f764c-fbf2-412b-bd0e-dec46848b302',
      'project_instance_id': '97b5edf4-1b13-489a-be08-aa30c37dd7b8',
      'arguments': <String, Object?>{},
    });
  });

  test('a kind this page does not know is refused, not drawn', () async {
    final fixture = Map<String, Object?>.of(_fixture());
    fixture['timeline_tracks_v2'] = [
      {
        'track_id': 'x',
        'kind': 'subtitle-effect',
        'clip_count': 0,
        'state': {
          'locked': false,
          'visible': true,
          'muted': false,
          'solo': false,
        },
      },
    ];
    final gateway = RemoteProjectGateway(transport: _Host(fixture));
    await expectLater(
      gateway.listTimelineTracks(await gateway.openProject('')),
      throwsA(
        isA<ProjectGatewayException>().having(
          (e) => e.code,
          'code',
          'WEB_TRACK_KIND_UNKNOWN',
        ),
      ),
    );
  });
}
