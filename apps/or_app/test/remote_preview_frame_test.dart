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
import 'package:or_app/support/web_preview_quality.dart';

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
  setUp(() async {
    await webPreviewQuality().setPreset(RemotePreviewPreset.p720);
    await webPreviewQuality().setFpsOverride(null);
  });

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
      expect(host.asked.single, contains('preset=720p'));
      expect(host.asked.single, isNot(contains('max_width')));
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

  test('the presets name their short side and target frame rate', () {
    expect(RemotePreviewPreset.p144.shortSide, 144);
    expect(RemotePreviewPreset.p360.shortSide, 360);
    expect(RemotePreviewPreset.p720.shortSide, 720);
    expect(RemotePreviewPreset.p1080.shortSide, 1080);
    expect(RemotePreviewPreset.p144.maxFps, 12);
    expect(RemotePreviewPreset.p360.maxFps, 15);
    expect(RemotePreviewPreset.p720.maxFps, 24);
    expect(RemotePreviewPreset.p360.wireName, '360p');
  });

  test(
    'each requested playback frame asks the host without stale substitution',
    () async {
      await webPreviewQuality().setPreset(RemotePreviewPreset.p360);
      await webPreviewQuality().setFpsOverride(30);
      final host = _MetaBytes();
      final gateway = RemoteProjectGateway(transport: host);
      final session = await gateway.openProject('');
      var clock = DateTime(2026, 1, 1, 12);
      gateway.now = () => clock;
      await gateway.previewTick(session);

      final first = await gateway.previewFramePng(
        session,
        ProjectRationalTime(BigInt.zero, 1),
        cache: false,
      );
      clock = clock.add(const Duration(milliseconds: 35));
      final second = await gateway.previewFramePng(
        session,
        ProjectRationalTime(BigInt.from(1), 30),
        cache: false,
      );
      expect(host.asked.length, 2);
      expect(
        identical(first, second),
        isFalse,
        reason:
            'a new frame must reach the image, not reuse the previous bytes',
      );
      await webPreviewQuality().setFpsOverride(null);
      await webPreviewQuality().setPreset(RemotePreviewPreset.p720);
    },
  );

  test('a preset frame reports its size and records bytes', () async {
    final host = _MetaBytes();
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');
    var clock = DateTime(2026, 1, 1, 12);
    gateway.now = () => clock;
    await gateway.previewTick(session);

    final first = await gateway.previewFramePng(
      session,
      ProjectRationalTime(BigInt.zero, 1),
      cache: false,
    );
    expect(host.asked.single, contains('preset=720p'));
    expect(host.asked.single, isNot(contains('max_width')));
    expect(first, _png());
    expect(gateway.previewStats?.preset, '720p');
    expect(gateway.previewStats?.width, 1280);
    expect(gateway.previewStats?.height, 720);
    expect(gateway.previewStats?.frames, 1);
    expect(gateway.previewStats?.totalBytes, _png().length);

    clock = clock.add(const Duration(milliseconds: 8));
    await gateway.previewFramePng(
      session,
      ProjectRationalTime(BigInt.from(1), 30),
      cache: false,
    );
    expect(host.asked.length, 2);
    expect(gateway.previewStats?.frames, 2);
    expect(gateway.previewStats?.totalBytes, _png().length * 2);

    clock = clock.add(const Duration(milliseconds: 50));
    await gateway.previewFramePng(
      session,
      ProjectRationalTime(BigInt.from(2), 30),
      cache: false,
    );
    expect(host.asked.length, 3);
    expect(gateway.previewStats?.frames, 3);
    expect(gateway.previewStats?.totalBytes, _png().length * 3);
    expect(gateway.previewStats!.fps, greaterThan(0));
    expect(gateway.previewStats!.kbps, greaterThan(0));

    await webPreviewQuality().setPreset(RemotePreviewPreset.p360);
    clock = clock.add(const Duration(seconds: 1));
    await gateway.previewFramePng(
      session,
      ProjectRationalTime(BigInt.from(3), 30),
      cache: false,
    );
    expect(host.asked.last, contains('preset=360p'));
    expect(gateway.previewStats?.preset, '360p');
    await webPreviewQuality().setPreset(RemotePreviewPreset.p720);
  });
}

class _MetaBytes extends _JsonOnly
    implements RemoteBinaryTransport, RemoteBinaryMetaTransport {
  final List<String> asked = [];

  @override
  Future<Map<String, Object?>> get(String path) async {
    if (path == '/api/preview/state') {
      return {
        'position': {'numerator': 0, 'denominator': 1},
        'playing': true,
        'width': 1920,
        'height': 1080,
        'generation': 1,
        'frame_sequence': 10,
        'carries_sound': true,
      };
    }
    return super.get(path);
  }

  @override
  Future<Uint8List> getBytes(String path) async {
    asked.add(path);
    return _png();
  }

  @override
  Future<RemoteBinaryReply> getBytesWithMeta(String path) async {
    asked.add(path);
    return RemoteBinaryReply(
      bytes: _png(),
      headers: const {
        'content-type': 'image/jpeg',
        'x-or-preview-preset': '720p',
        'x-or-preview-width': '1280',
        'x-or-preview-height': '720',
      },
    );
  }
}
