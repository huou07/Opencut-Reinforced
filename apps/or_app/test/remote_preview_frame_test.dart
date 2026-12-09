// A still from the host's own frame route, and the two ways it can be missing.
//
// The window draws its preview through a platform texture, which a browser cannot read;
// `test/fixtures/preview-frame.png` is a 2x2 picture written by the same PNG the host
// sends, so a lane can hold the bytes end to end without a renderer.
import 'dart:io';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_gateway.dart'
    show ProjectGatewayException, ProjectRationalTime;
import 'package:or_app/project/remote_project_gateway.dart';

class _JsonOnly implements RemoteProjectTransport {
  @override
  Future<Map<String, Object?>> get(String path) async {
    if (path == '/api/preview/state') {
      // A host whose runtime has published a position but no programme: no content
      // end, no rate. The page must read that as absent, not as zero.
      return {
        'position': {'numerator': 0, 'denominator': 1},
        'playing': false,
        'width': 0,
        'height': 0,
        'generation': 0,
        'frame_sequence': 0,
        'carries_sound': true,
      };
    }
    return {
      'project_id': 'a7f1',
      'project_instance_id': 'b8e2',
      'project_revision': 1,
      'name': 'Fixture',
      'dirty': false,
    };
  }

  @override
  Future<Map<String, Object?>> post(
    String path,
    Map<String, Object?> body,
  ) async => const {};

  @override
  Stream<Map<String, Object?>> events() => const Stream.empty();
}

class _Bytes extends _JsonOnly implements RemoteBinaryTransport {
  _Bytes(this.answer);

  final Uint8List answer;
  final List<String> asked = [];

  @override
  Future<Uint8List> getBytes(String path) async {
    asked.add(path);
    return answer;
  }
}

Uint8List _png() => File('test/fixtures/preview-frame.png').readAsBytesSync();

void main() {
  test(
    'the still carries the host\'s bytes and the position asked for',
    () async {
      final host = _Bytes(_png());
      final gateway = RemoteProjectGateway(transport: host);
      final session = await gateway.openProject('');

      final bytes = await gateway.previewFramePng(
        session,
        ProjectRationalTime(BigInt.from(3), 2),
      );

      expect(bytes, _png(), reason: 'the picture is not re-encoded on the way');
      expect(bytes.take(8).toList(), [
        137,
        80,
        78,
        71,
        13,
        10,
        26,
        10,
      ], reason: 'a PNG signature, which is what the route sends');
      expect(host.asked.single, contains('numerator=3'));
      expect(host.asked.single, contains('denominator=2'));
      expect(host.asked.single, contains('max_width=1280'));
    },
  );

  test(
    'a transport that cannot carry bytes says so instead of returning none',
    () async {
      final gateway = RemoteProjectGateway(transport: _JsonOnly());
      final session = await gateway.openProject('');
      expect(
        () => gateway.previewFramePng(
          session,
          ProjectRationalTime(BigInt.zero, 1),
        ),
        throwsA(
          isA<ProjectGatewayException>().having(
            (error) => error.code,
            'code',
            'WEB_FRAME_UNREADABLE',
          ),
        ),
      );
    },
  );

  test(
    'an unpaced programme reports its content end and rate as absent',
    () async {
      final host = _JsonOnly();
      final gateway = RemoteProjectGateway(transport: host);
      final state = await gateway.previewState(await gateway.openProject(''));

      expect(state.contentEnd, isNull);
      expect(state.sequenceFrameRate, isNull);
    },
  );
}
