// The transport on the page: play, pause, seek, step and the six speeds.
//
// The host answers `/api/preview/transport` with the same body `GET /api/preview/state`
// answers, so these lanes pin two things: the verb the page put in the body, and that the
// state comes back parsed from the HOST's position rather than the one the page asked for.
import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_gateway.dart'
    show ProjectGatewayException, ProjectPreviewFrameStep, ProjectRationalTime;
import 'package:or_app/project/remote_project_gateway.dart';

class _Host implements RemoteProjectTransport {
  _Host({this.refusal});

  final Map<String, Object?>? refusal;
  final List<Map<String, Object?>> sent = [];

  @override
  Future<Map<String, Object?>> post(
    String path,
    Map<String, Object?> body,
  ) async {
    sent.add({'path': path, ...body});
    final refusal = this.refusal;
    if (refusal != null) return Map<String, Object?>.of(refusal);
    // The runtime's own answer, which snaps a seek to the frame it can draw: the page
    // asked for 7/2 and is told 5/1.
    return {
      'position': {'numerator': 5, 'denominator': 1},
      'playing': body['action'] == 'play',
      'width': 640,
      'height': 360,
      'generation': 7,
      'frame_sequence': 42,
      'carries_sound': true,
      'content_end': {'numerator': 30, 'denominator': 1},
      'frame_rate': {'numerator': 25, 'denominator': 25},
    };
  }

  @override
  Future<Map<String, Object?>> get(String path) async => {
    'project_id': 'a7f1',
    'project_instance_id': 'b8e2',
    'project_revision': 7,
    'name': 'Fixture',
    'dirty': false,
  };

  @override
  Stream<Map<String, Object?>> events() =>
      const Stream<Map<String, Object?>>.empty();
}

void main() {
  test('every verb is one POST to the transport route', () async {
    final host = _Host();
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');

    await gateway.previewPlay(session);
    await gateway.previewPause(session);
    await gateway.previewSeek(session, ProjectRationalTime(BigInt.from(7), 2));
    await gateway.previewStep(session, ProjectPreviewFrameStep.next);
    await gateway.previewStep(session, ProjectPreviewFrameStep.previous);
    await gateway.previewSetSpeed(session, 1.5);

    expect(
      host.sent.every((body) => body['path'] == '/api/preview/transport'),
      isTrue,
      reason: 'one route answers all six, because they are one channel',
    );
    expect(host.sent[0], {
      'path': '/api/preview/transport',
      'action': 'play',
      // The browser plays the programme itself; the host device stays silent.
      'host_audio': false,
    });
    expect(host.sent[1]['action'], 'pause');
    expect(host.sent[2]['action'], 'seek');
    expect(host.sent[2]['position'], {
      'numerator': 7,
      'denominator': 2,
    }, reason: 'a time goes on the wire as a number, not as a BigInt');
    expect(host.sent[3]['action'], 'step');
    expect(host.sent[3]['forward'], isTrue);
    expect(
      host.sent[4]['forward'],
      isFalse,
      reason: 'the previous-frame step is the same verb the other way',
    );
    expect(host.sent[5], {
      'path': '/api/preview/transport',
      'action': 'speed',
      'speed': 1.5,
    });
  });

  test(
    'the answer is the position the host drew, not the one asked for',
    () async {
      final host = _Host();
      final gateway = RemoteProjectGateway(transport: host);
      final session = await gateway.openProject('');

      final seeked = await gateway.previewSeek(
        session,
        ProjectRationalTime(BigInt.from(7), 2),
      );

      expect(seeked.position.numerator, BigInt.from(5));
      expect(seeked.position.denominator, 1);
      expect(seeked.playing, isFalse);
      expect(seeked.contentEnd?.numerator, BigInt.from(30));
      expect(seeked.sequenceFrameRate?.numerator, 25);

      final played = await gateway.previewPlay(session);
      expect(played.playing, isTrue, reason: 'the host says it is running');
    },
  );

  test('a seek is a body JSON can encode', () async {
    final host = _Host();
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');

    await gateway.previewSeek(session, ProjectRationalTime(BigInt.from(7), 2));

    // Exactly what the transport does before the bytes leave the page. A `BigInt` inside
    // the position is not something `dart:convert` can write, and no earlier lane would
    // have said so, because they all read the map rather than encode it.
    expect(
      () => jsonEncode(host.sent.single),
      returnsNormally,
      reason: 'the page must be able to send the body it built',
    );
  });

  test('a meter reset is its own route and answers the state shape', () async {
    final host = _Host();
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');

    final reset = await gateway.previewResetMeters(session);

    expect(host.sent.single['path'], '/api/preview/meters');
    expect(
      host.sent.single.containsKey('action'),
      isFalse,
      reason: 'the route is the verb; a second name inside it would be a second decoder',
    );
    expect(
      reset.position.numerator,
      BigInt.from(5),
      reason: 'the host answers where its transport stands after the reset',
    );
    expect(reset.sequenceFrameRate?.numerator, 25);
  });

  test('a refused speed keeps the host\'s code', () async {
    final host = _Host(
      refusal: {
        'code': 'INVALID_PREVIEW_SPEED',
        'message': 'preview speed must be 0.25, 0.5, 0.75, 1, 1.5 or 2',
      },
    );
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');

    await expectLater(
      () => gateway.previewSetSpeed(session, 3.0),
      throwsA(
        isA<ProjectGatewayException>().having(
          (error) => error.code,
          'code',
          'INVALID_PREVIEW_SPEED',
        ),
      ),
    );
  });
}
