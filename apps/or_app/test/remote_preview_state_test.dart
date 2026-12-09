// The transport bar's numbers in a browser, from the shape the route answers.
//
// `test/fixtures/preview-state.json` is the body `crates/or_web/tests/server.rs`
// asserts its own `/api/preview/state` route produces, so the fixture cannot drift from
// the route without a Rust lane failing first.
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/project/remote_project_gateway.dart';

class _Host implements RemoteProjectTransport {
  _Host(this.state);

  final Map<String, Object?> state;

  @override
  Future<Map<String, Object?>> get(String path) async => switch (path) {
    '/api/preview/state' => state,
    _ => {
      'project_id': 'fa7f6d7a-0000-4000-8000-000000000001',
      'project_instance_id': '2c8b9d68-0000-4000-8000-000000000002',
      'project_revision': 4,
      'name': 'Demo',
    },
  };

  @override
  Future<Map<String, Object?>> post(
    String path,
    Map<String, Object?> body,
  ) async => const {};
  @override
  Stream<Map<String, Object?>> events() =>
      const Stream<Map<String, Object?>>.empty();
}

Map<String, Object?> _fixture() =>
    jsonDecode(File('test/fixtures/preview-state.json').readAsStringSync())
        as Map<String, Object?>;

void main() {
  test('the host\'s transport becomes the window\'s preview state', () async {
    final gateway = RemoteProjectGateway(transport: _Host(_fixture()));
    final state = await gateway.previewState(await gateway.openProject(''));

    expect(state.position.numerator, BigInt.from(3));
    expect(state.position.denominator, 2);
    expect(state.playing, isTrue);
    expect(state.width, 640);
    expect(state.height, 360);
    expect(state.generation, BigInt.from(7));
    expect(state.frameSequence, BigInt.from(42));
    expect(state.carriesSound, isTrue);
  });

  test('what the route does not carry stays absent rather than zero', () async {
    final gateway = RemoteProjectGateway(transport: _Host(_fixture()));
    final state = await gateway.previewState(await gateway.openProject(''));

    // The meters and the scopes are not on this route. A meter drawn at silence because
    // nobody measured it would be lying slowly.
    expect(state.scopes, isNull);
    expect(state.trackLevels, isEmpty);
    expect(state.masterLevels, isNull);
    expect(state.presentedTime, isNull);
    expect(state.errorCode, isNull);

    // The content end and the rate ARE carried, because a page needs them to know
    // whether there is a picture at the playhead at all: without them the viewer drew
    // its empty-project placeholder over a programme that has clips.
    expect(state.contentEnd?.numerator, BigInt.from(30));
    expect(state.contentEnd?.denominator, 1);
    expect(state.sequenceFrameRate?.numerator, 25);
    expect(state.sequenceFrameRate?.denominator, 25);
  });

  test('an answer without a position is refused, not read as zero', () async {
    final gateway = RemoteProjectGateway(transport: _Host({'playing': true}));
    await expectLater(
      gateway.previewState(await gateway.openProject('')),
      throwsA(
        isA<ProjectGatewayException>().having(
          (e) => e.code,
          'code',
          'WEB_PREVIEW_UNREADABLE',
        ),
      ),
    );
  });
}
